import { App } from 'aws-cdk-lib'
import { BduWorkStack } from '../lib/stack'

const app = new App()
new BduWorkStack(app, 'BduWork', {
  env: { account: process.env.CDK_DEFAULT_ACCOUNT, region: process.env.CDK_DEFAULT_REGION ?? 'us-east-2' },
  description: 'Plataforma de trabajo de BDU (reemplazo de monday.com)',
  memberDomains: app.node.tryGetContext('memberDomains') ?? 'bdunity.com',
  adminEmails: process.env.ADMIN_EMAILS ?? app.node.tryGetContext('adminEmails') ?? '',
})
