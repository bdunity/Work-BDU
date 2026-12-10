import { CfnOutput, Duration, Fn, RemovalPolicy, Stack, Tags, type StackProps } from 'aws-cdk-lib'
import * as amplify from 'aws-cdk-lib/aws-amplify'
import * as cognito from 'aws-cdk-lib/aws-cognito'
import * as ec2 from 'aws-cdk-lib/aws-ec2'
import * as lambda from 'aws-cdk-lib/aws-lambda'
import * as logs from 'aws-cdk-lib/aws-logs'
import * as rds from 'aws-cdk-lib/aws-rds'
import * as secrets from 'aws-cdk-lib/aws-secretsmanager'
import type { Construct } from 'constructs'
import * as path from 'node:path'

export interface BduWorkProps extends StackProps {
  /** Dominios cuyos correos entran como equipo (los demás sólo si los invitan) */
  memberDomains: string
  /** Correos con permisos de administración (importar desde monday, etc.) */
  adminEmails: string
}

/**
 * Todo lo que necesita la plataforma en AWS:
 * - Amplify Hosting para la web (bdu-web)
 * - Lambda (Rust, ARM) con URL pública para la API; la API valida cada sesión
 * - PostgreSQL en RDS dentro de una red privada
 * - Cognito para iniciar sesión
 *
 * Costo aproximado: 20–30 USD/mes (la base de datos es casi todo).
 */
export class BduWorkStack extends Stack {
  constructor(scope: Construct, id: string, props: BduWorkProps) {
    super(scope, id, props)
    Tags.of(this).add('proyecto', 'bdu-work')

    // ---------- Red ----------
    // Una instancia NAT pequeña (≈3 USD/mes) en lugar de un NAT Gateway (≈33 USD/mes):
    // la API necesita salir a internet (llaves de Cognito, monday, correo).
    const nat = ec2.NatProvider.instanceV2({
      // t4g.micro: el plan gratuito de AWS no permite t4g.nano.
      instanceType: ec2.InstanceType.of(ec2.InstanceClass.T4G, ec2.InstanceSize.MICRO),
      defaultAllowedTraffic: ec2.NatTrafficDirection.OUTBOUND_ONLY,
    })
    const vpc = new ec2.Vpc(this, 'Vpc', {
      maxAzs: 2,
      natGateways: 1,
      natGatewayProvider: nat,
      subnetConfiguration: [
        { name: 'publica', subnetType: ec2.SubnetType.PUBLIC, cidrMask: 24 },
        { name: 'app', subnetType: ec2.SubnetType.PRIVATE_WITH_EGRESS, cidrMask: 24 },
        { name: 'datos', subnetType: ec2.SubnetType.PRIVATE_ISOLATED, cidrMask: 24 },
      ],
    })
    // La instancia NAT sólo acepta tráfico que venga de dentro de la red.
    nat.connections.allowFrom(ec2.Peer.ipv4(vpc.vpcCidrBlock), ec2.Port.allTraffic(), 'Salida a internet desde la red privada')

    // ---------- Base de datos ----------
    const db = new rds.DatabaseInstance(this, 'Db', {
      engine: rds.DatabaseInstanceEngine.postgres({ version: rds.PostgresEngineVersion.VER_16 }),
      instanceType: ec2.InstanceType.of(ec2.InstanceClass.T4G, ec2.InstanceSize.MICRO),
      vpc,
      vpcSubnets: { subnetType: ec2.SubnetType.PRIVATE_ISOLATED },
      credentials: rds.Credentials.fromGeneratedSecret('bdu'),
      databaseName: 'bdu',
      allocatedStorage: 20,
      maxAllocatedStorage: 100,
      storageType: rds.StorageType.GP3,
      storageEncrypted: true,
      // El plan gratuito de AWS solo permite 1 día de respaldo automático. Subir a 7 al pasar a plan de pago.
      backupRetention: Duration.days(Number(this.node.tryGetContext("backupDays") ?? 1)),
      deletionProtection: true,
      removalPolicy: RemovalPolicy.SNAPSHOT,
      publiclyAccessible: false,
      cloudwatchLogsExports: ['postgresql'],
      cloudwatchLogsRetention: logs.RetentionDays.ONE_MONTH,
    })

    // Token de lectura de monday para el importador. Se llena a mano desde la consola.
    const mondaySecret = new secrets.Secret(this, 'MondayToken', {
      description: 'Token personal de la API de monday (sólo lectura) en el campo "token"',
      generateSecretString: { secretStringTemplate: '{"token":""}', generateStringKey: 'placeholder' },
    })

    // ---------- Inicio de sesión ----------
    const userPool = new cognito.UserPool(this, 'Users', {
      userPoolName: 'bdu-work',
      // Cualquiera puede crear su cuenta, pero la API sólo deja pasar al equipo
      // (dominio de BDU) y a los invitados que alguien dio de alta en un tablero.
      selfSignUpEnabled: true,
      signInAliases: { email: true },
      autoVerify: { email: true },
      standardAttributes: {
        email: { required: true, mutable: true },
        fullname: { required: true, mutable: true },
      },
      passwordPolicy: { minLength: 10, requireSymbols: false },
      accountRecovery: cognito.AccountRecovery.EMAIL_ONLY,
      featurePlan: cognito.FeaturePlan.ESSENTIALS,
      removalPolicy: RemovalPolicy.RETAIN,
    })
    const domain = userPool.addDomain('Domain', {
      cognitoDomain: { domainPrefix: `bdu-work-${this.account}` },
      managedLoginVersion: cognito.ManagedLoginVersion.NEWER_MANAGED_LOGIN,
    })

    // ---------- Web (Amplify Hosting, publicación manual desde GitHub Actions) ----------
    const web = new amplify.CfnApp(this, 'Web', {
      name: 'bdu-work',
      platform: 'WEB',
      customRules: [
        {
          // Cualquier ruta de la aplicación sirve index.html
          source: '</^[^.]+$|\\.(?!(css|gif|ico|jpg|js|png|txt|svg|woff|woff2|ttf|map|json|webp)$)([^.]+$)/>',
          target: '/index.html',
          status: '200',
        },
      ],
    })
    const branch = new amplify.CfnBranch(this, 'WebMain', {
      appId: web.attrAppId,
      branchName: 'main',
      stage: 'PRODUCTION',
    })
    const webUrl = `https://main.${web.attrDefaultDomain}`

    const client = userPool.addClient('WebClient', {
      userPoolClientName: 'bdu-web',
      generateSecret: false,
      preventUserExistenceErrors: true,
      authFlows: { userSrp: true },
      oAuth: {
        flows: { authorizationCodeGrant: true },
        scopes: [cognito.OAuthScope.OPENID, cognito.OAuthScope.EMAIL, cognito.OAuthScope.PROFILE],
        callbackUrls: [`${webUrl}/auth/callback`, 'http://localhost:5173/auth/callback'],
        logoutUrls: [webUrl, 'http://localhost:5173'],
      },
      idTokenValidity: Duration.hours(1),
      accessTokenValidity: Duration.hours(1),
      refreshTokenValidity: Duration.days(30),
    })
    new cognito.CfnManagedLoginBranding(this, 'LoginBranding', {
      userPoolId: userPool.userPoolId,
      clientId: client.userPoolClientId,
      useCognitoProvidedValues: true,
    })

    // ---------- API ----------
    const api = new lambda.Function(this, 'Api', {
      functionName: 'bdu-work-api',
      runtime: lambda.Runtime.PROVIDED_AL2023,
      architecture: lambda.Architecture.ARM_64,
      handler: 'bootstrap',
      code: lambda.Code.fromAsset(path.join(__dirname, '../../api/target/lambda/bdu-api')),
      memorySize: 512,
      // El importador de monday puede tardar varios minutos
      timeout: Duration.minutes(5),
      vpc,
      vpcSubnets: { subnetType: ec2.SubnetType.PRIVATE_WITH_EGRESS },
      paramsAndSecrets: lambda.ParamsAndSecretsLayerVersion.fromVersion(lambda.ParamsAndSecretsVersions.V1_0_103),
      logGroup: new logs.LogGroup(this, 'ApiLogs', {
        retention: logs.RetentionDays.THREE_MONTHS,
      }),
      environment: {
        AUTH_MODE: 'cognito',
        COGNITO_USER_POOL_ID: userPool.userPoolId,
        COGNITO_CLIENT_ID: client.userPoolClientId,
        COGNITO_DOMAIN: `${domain.domainName}.auth.${this.region}.amazoncognito.com`,
        DB_SECRET_ARN: db.secret!.secretArn,
        MONDAY_SECRET_ARN: mondaySecret.secretArn,
        MEMBER_DOMAINS: props.memberDomains,
        ADMIN_EMAILS: props.adminEmails,
        CORS_ORIGINS: `${webUrl},http://localhost:5173`,
        RUST_LOG: 'info,sqlx=warn',
      },
    })
    db.secret!.grantRead(api)
    mondaySecret.grantRead(api)
    db.connections.allowDefaultPortFrom(api, 'API hacia PostgreSQL')
    const apiUrl = api.addFunctionUrl({ authType: lambda.FunctionUrlAuthType.NONE })
    // Quitamos la "/" final para usarla como origen
    const apiOrigin = `https://${Fn.select(2, Fn.split('/', apiUrl.url))}`

    new CfnOutput(this, 'WebUrl', { value: webUrl })
    new CfnOutput(this, 'ApiOrigin', { value: apiOrigin })
    new CfnOutput(this, 'AmplifyAppId', { value: web.attrAppId })
    new CfnOutput(this, 'AmplifyBranch', { value: branch.branchName })
    new CfnOutput(this, 'UserPoolId', { value: userPool.userPoolId })
    new CfnOutput(this, 'WebClientId', { value: client.userPoolClientId })
    new CfnOutput(this, 'MondaySecretName', { value: mondaySecret.secretName })
  }
}
