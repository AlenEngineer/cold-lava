//! One change to one item: checked, written safely, read back.

use crate::model::{EditError, EditRequest, EditResult};
use crate::workspace::Workspace;

pub fn apply(_ws: &mut Workspace, _req: &EditRequest) -> Result<EditResult, EditError> {
    todo!("edit::apply")
}
