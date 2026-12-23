use tv_core::provider::{Ctx, PageRequest, Provider};
use tv_core::registry::Registry;

pub const USAGE: &str =
    "usage: tvbench source list [--json]\n       tvbench source items ID [--json]";

const ITEMS_PER_ROW: usize = 200;

pub fn is_source(args: &[String]) -> bool {
    args.first().is_some_and(|a| a == "source")
}

pub fn run(args: &[String], registry: &Registry) -> Result<String, String> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["source", "list"] => Ok(list(registry, false)),
        ["source", "list", "--json"] => Ok(list(registry, true)),
        ["source", "items", id] => items(registry, id, false),
        ["source", "items", id, "--json"] => items(registry, id, true),
        _ => Err(USAGE.to_string()),
    }
}

fn list(registry: &Registry, json: bool) -> String {
    let ctx = Ctx::default();
    let rows: Vec<serde_json::Value> = registry
        .entries()
        .into_iter()
        .map(|e| {
            let health = match registry.get(&e.id) {
                Some(p) => match pollster::block_on(p.health(&ctx)) {
                    Ok(h) => format!("{h:?}").to_lowercase(),
                    Err(err) => format!("error: {err}"),
                },
                None if !e.enabled => "disabled".to_string(),
                None => "not built".to_string(),
            };
            serde_json::json!({ "id": e.id, "type": e.kind, "name": e.name, "health": health })
        })
        .collect();
    if json {
        return serde_json::Value::Array(rows).to_string() + "\n";
    }
    rows.iter()
        .map(|r| {
            format!(
                "{}  {}  {}\n",
                r["id"].as_str().unwrap_or_default(),
                r["type"].as_str().unwrap_or_default(),
                r["health"].as_str().unwrap_or_default()
            )
        })
        .collect()
}

fn row_items(p: &dyn Provider, ctx: &Ctx) -> Result<Vec<serde_json::Value>, String> {
    let browse = p.browse().ok_or("this source has nothing to browse")?;
    let mut out = Vec::new();
    for row in pollster::block_on(browse.home_rows(ctx)).map_err(|e| e.to_string())? {
        let page =
            pollster::block_on(browse.row_items(ctx, &row.id, PageRequest::first(ITEMS_PER_ROW)))
                .map_err(|e| format!("{}: {e}", row.title))?;
        for i in page.items {
            out.push(serde_json::json!({
                "row": row.title,
                "id": i.id.to_string(),
                "title": i.title,
                "subtitle": i.subtitle,
                "live": i.live,
            }));
        }
    }
    Ok(out)
}

fn items(registry: &Registry, id: &str, json: bool) -> Result<String, String> {
    let p = registry
        .get(id)
        .ok_or_else(|| format!("no enabled source has the id {id}. See tvbench source list"))?;
    let rows = row_items(p.as_ref(), &Ctx::default())?;
    if json {
        return Ok(serde_json::Value::Array(rows).to_string() + "\n");
    }
    let mut out: String = rows
        .iter()
        .map(|r| {
            format!(
                "{}\n    {}\n    {}\n",
                r["title"].as_str().unwrap_or_default(),
                r["subtitle"].as_str().unwrap_or_default(),
                r["id"].as_str().unwrap_or_default()
            )
        })
        .collect();
    out.push_str(&tv_core::count::counted(rows.len(), "item"));
    out.push('\n');
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn go(args: &[&str]) -> Result<String, String> {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        assert!(is_source(&args));
        run(&args, &crate::data::default_registry())
    }

    #[test]
    fn list_names_each_source_with_its_type_and_health() {
        assert_eq!(go(&["source", "list"]).unwrap(), "demo  demo  ok\n");
        let v: serde_json::Value =
            serde_json::from_str(&go(&["source", "list", "--json"]).unwrap()).unwrap();
        assert_eq!(v[0]["type"], "demo");
    }

    #[test]
    fn items_lists_the_home_rows_of_one_source_and_an_unknown_id_is_an_error() {
        let text = go(&["source", "items", "demo"]).unwrap();
        assert!(text.contains("demo:movie-1"), "{text}");
        let v: serde_json::Value =
            serde_json::from_str(&go(&["source", "items", "demo", "--json"]).unwrap()).unwrap();
        let count = tv_core::count::counted(v.as_array().unwrap().len(), "item");
        assert!(text.ends_with(&format!("{count}\n")));
        assert!(
            go(&["source", "items", "nope"])
                .unwrap_err()
                .contains("nope")
        );
    }

    #[test]
    fn anything_else_prints_the_usage() {
        assert_eq!(go(&["source"]).unwrap_err(), USAGE);
        assert_eq!(go(&["source", "list", "--wat"]).unwrap_err(), USAGE);
    }
}
