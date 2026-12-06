mod registration;

use super::HelperService;
use crate::helper_link::HelperLinkManager;
use crate::service::HelperServiceFailure;

impl HelperService for HelperLinkManager {
    fn run_service() -> Result<(), HelperServiceFailure> {
        registration::run_service()
    }
}
