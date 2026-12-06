#[laravel::query]
pub struct PageQuery {
    #[default = 100]
    #[validate(min_value(1), max_value(500))]
    limit: u32,
    #[default = 0]
    offset: u64,
}

impl PageQuery {
    pub fn limit(&self) -> u64 {
        u64::from(self.limit)
    }

    pub fn offset(&self) -> u64 {
        self.offset
    }
}
