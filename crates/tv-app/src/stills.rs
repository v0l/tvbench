use std::sync::Arc;

use tv_core::setup::{ApiError, QuickConnectState, Ticket};
use tv_core::sources::{Account, Connector, Found, Library, Report, Values};

use crate::app::App;

struct Offline(Arc<dyn Connector>);

impl Connector for Offline {
    fn discover(&self) -> Result<Vec<Found>, String> {
        Ok(Vec::new())
    }

    fn test(&self, values: &Values, credential: Option<&str>) -> Result<Report, String> {
        self.0.test(values, credential)
    }

    fn sign_in(&self, values: &Values, user: &str, password: &str) -> Result<Account, ApiError> {
        self.0.sign_in(values, user, password)
    }

    fn quick_connect_start(&self, values: &Values) -> Result<Ticket, ApiError> {
        self.0.quick_connect_start(values)
    }

    fn quick_connect_poll(
        &self,
        values: &Values,
        secret: &str,
    ) -> Result<QuickConnectState, ApiError> {
        self.0.quick_connect_poll(values, secret)
    }

    fn quick_connect_finish(&self, values: &Values, secret: &str) -> Result<Account, ApiError> {
        self.0.quick_connect_finish(values, secret)
    }

    fn libraries(&self, values: &Values, credential: Option<&str>) -> Result<Vec<Library>, String> {
        self.0.libraries(values, credential)
    }

    fn folders(&self, path: &str) -> Result<Vec<String>, String> {
        self.0.folders(path)
    }

    fn action(
        &self,
        key: &str,
        values: &Values,
        credential: Option<&str>,
        input: &Values,
    ) -> Result<String, String> {
        self.0.action(key, values, credential, input)
    }
}

pub fn freeze(app: &mut App) {
    app.wall_clock = Box::new(|| "12:00".to_string());
    let kinds: Vec<&'static str> = app
        .env
        .data
        .registry
        .types()
        .into_iter()
        .map(|s| s.kind)
        .collect();
    for kind in kinds {
        if let Some(inner) = app.env.data.registry.connector(kind) {
            app.env
                .data
                .registry
                .set_connector(kind, Arc::new(Offline(inner)));
        }
    }
}
