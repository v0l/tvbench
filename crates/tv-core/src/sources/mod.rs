pub mod connect;
pub mod editor;
pub mod manage;
pub mod share;
pub mod spec;

#[cfg(test)]
mod tests;

pub use connect::{Account, Connector, Found, Library, Report, Sweep};
pub use editor::Editor;
pub use manage::Book;
pub use spec::{Action, ConfigSpec, Field, FieldKind, SignIn, Store, Values, When};

pub fn built_in_spec(kind: &'static str, title: &'static str) -> ConfigSpec {
    ConfigSpec::new(kind, title, "A built in test library", "source").unlisted()
}
