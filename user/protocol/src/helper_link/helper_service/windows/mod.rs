mod service_start;

use super::HelperService;
use crate::helper_link::HelperLinkManager;
use crate::service::HelperServiceFailure;

impl HelperService for HelperLinkManager {
    fn run_service() -> Result<(), HelperServiceFailure> {
        service_start::run_service()
    }
}
