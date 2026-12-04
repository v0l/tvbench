pub mod geom;

pub const APP_NAME: &str = "tvbench";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_name_is_stable() {
        assert_eq!(APP_NAME, "tvbench");
    }
}
