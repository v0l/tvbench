use tv_core::provider::{Page, PageRequest, ProviderError, ProviderResult};

pub fn paged<T: Clone>(all: Vec<T>, page: &PageRequest) -> ProviderResult<Page<T>> {
    let start = match &page.cursor {
        None => 0,
        Some(c) => c.parse::<usize>().map_err(|_| ProviderError::NotFound)?,
    };
    let total = all.len();
    let end = (start + page.limit.max(1)).min(total);
    let items = all.get(start..end).unwrap_or(&[]).to_vec();
    Ok(Page {
        items,
        total: Some(total),
        next: if end < total {
            Some(end.to_string())
        } else {
            None
        },
    })
}
