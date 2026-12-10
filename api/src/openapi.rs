use utoipa::OpenApi;

use crate::routes::{boards, items, users, workspaces};

/// Contrato de la API. El frontend (bdu-web) genera sus tipos a partir de aquí.
#[derive(OpenApi)]
#[openapi(
    info(title = "BDU API", description = "API de la plataforma de trabajo de BDU"),
    servers((url = "/v1")),
    paths(
        users::me, users::list, users::notifications, users::mark_read,
        workspaces::list, workspaces::create, workspaces::create_folder,
        boards::get, boards::create, boards::patch,
        boards::create_group, boards::patch_group, boards::delete_group,
        boards::create_column, boards::patch_column, boards::delete_column,
        boards::add_member, boards::activity,
        boards::create_automation, boards::patch_automation,
        items::list, items::create, items::get, items::patch,
        items::set_value, items::press_button, items::add_update,
        crate::routes::admin::import_workspace,
    ),
    components(schemas(crate::model::ColumnType, crate::error::ErrorBody)),
)]
pub struct ApiDoc;
