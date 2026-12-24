//! Runs the browser window as `--helper site-browser` and talks to it in lines of JSON.

use std::sync::Arc;

use super::browser::{BrowserSession, OpenRequest, SiteBrowser, Visit};
use crate::prelude::*;

pub struct BrowserProcess;

impl SiteBrowser for BrowserProcess {
    fn open(
        &self,
        _request: &OpenRequest,
        _visit: Arc<dyn Visit>,
        _cancel: &task::CancelToken,
    ) -> Result<Option<BrowserSession>> {
        todo!()
    }
}
