use lindworm::prelude::*;

/// Say here what is in this table. The editor shows this text above it.
#[derive(Row)]
pub struct {Type} {
    /// Each field is a column of the table. Say here what it is for.
    #[default(1)]
    pub amount: Fx,
}
