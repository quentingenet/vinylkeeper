//! The account of the member signed in (the /me routes of app/services/user_service.py)

use vinylkeeper_domain::user::{Currency, Language, Member};

use crate::auth::MemberRepository;
use crate::error::AppError;

pub struct AccountService<R> {
    members: R,
}

impl<R: MemberRepository> AccountService<R> {
    pub fn new(members: R) -> Self {
        Self { members }
    }

    pub async fn set_preferred_currency(
        &self,
        member: &Member,
        currency: Currency,
    ) -> Result<(), AppError> {
        self.members
            .set_preferred_currency(member.id, currency)
            .await
    }

    /// None follows the language of the device
    pub async fn set_language(
        &self,
        member: &Member,
        language: Option<Language>,
    ) -> Result<(), AppError> {
        self.members.set_language(member.id, language).await
    }
}
