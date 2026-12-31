//! 첫 실행 단계(언어, 모델 받기, 권한, 단축키와 연습)의 순서와 앱을 다시 열었을 때 이어 갈 단계

use serde::{Deserialize, Serialize};

/// 첫 실행 단계, 마지막 단계에서 "시작하기" 를 누르면 `Done` 이 된다
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    /// 주로 말하는 언어 고르기
    Language,
    /// 받아쓰기 모델 받기
    Model,
    /// 마이크와 손쉬운 사용 권한
    Permissions,
    /// 단축키 익히기와 연습
    Practice,
    /// 첫 실행을 마쳤다
    Done,
}

/// 첫 실행에서 차례로 보이는 단계, 마친 표시(`Done`)는 넣지 않는다
const ORDER: [Step; 4] = [
    Step::Language,
    Step::Model,
    Step::Permissions,
    Step::Practice,
];

/// 이 기기에서 보일 첫 실행 단계, 언어와 모델 단계는 어느 기기에서나 보인다
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offer {
    /// 켤 수 있는 권한이 하나라도 있다(`crate::permission::Permissions::needs_step`)
    pub permissions: bool,
    /// 받아쓰기 단축키가 있는 데스크톱이다
    pub practice: bool,
}

impl Offer {
    /// 이 단계를 이 기기에서 보이면 참이다
    #[must_use]
    pub const fn includes(self, step: Step) -> bool {
        match step {
            Step::Language | Step::Model => true,
            Step::Permissions => self.permissions,
            Step::Practice => self.practice,
            Step::Done => false,
        }
    }

    /// 이 기기에서 보일 단계를 차례대로 돌려준다
    pub fn steps(self) -> impl Iterator<Item = Step> {
        ORDER.into_iter().filter(move |step| self.includes(*step))
    }

    /// 머리 막대에 보일 `(몇 번째, 모두 몇)`, 이 기기에서 보이지 않는 단계와 `Done` 은 `None` 이다
    #[must_use]
    pub fn position(self, step: Step) -> Option<(usize, usize)> {
        let index = self.steps().position(|shown| shown == step)?;
        Some((index + 1, self.steps().count()))
    }
}

/// 저장할 첫 실행 단계
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetSetupArgs {
    pub step: Step,
}

impl Step {
    /// 보관함 설정 표에서 이 값을 담는 키
    pub const SETTING_KEY: &'static str = "setup_step";

    /// 설정 표에 적는 값
    #[must_use]
    pub const fn setting_value(self) -> &'static str {
        match self {
            Self::Language => "language",
            Self::Model => "model",
            Self::Permissions => "permissions",
            Self::Practice => "practice",
            Self::Done => "done",
        }
    }

    /// 설정 표의 값을 읽는다, 모르는 값이면 `None`
    #[must_use]
    pub fn from_setting(value: &str) -> Option<Self> {
        [
            Self::Language,
            Self::Model,
            Self::Permissions,
            Self::Practice,
            Self::Done,
        ]
        .into_iter()
        .find(|step| step.setting_value() == value)
    }

    /// 다음 단계, 이 기기에서 보이지 않는 단계는 건너뛰고 마지막 단계 다음은 `Done` 이다
    #[must_use]
    pub fn next(self, offer: Offer) -> Self {
        ORDER
            .into_iter()
            .skip_while(|step| *step != self)
            .skip(1)
            .find(|step| offer.includes(*step))
            .unwrap_or(Self::Done)
    }

    /// 이 기기에서 보일 단계, 저장된 단계가 이 기기에서 보이지 않으면 그다음 단계다
    #[must_use]
    pub fn shown(self, offer: Offer) -> Self {
        if self == Self::Done || offer.includes(self) {
            self
        } else {
            self.next(offer)
        }
    }

    /// 앱을 열 때 보일 단계
    ///
    /// 언어를 고르지 않았으면 언제나 언어 단계다, 단계 기록 없이 언어를 고른 보관함은 이 기록이 생기기 전에 첫 실행을 마친 것으로 본다,
    /// 언어를 저장한 뒤 다음 단계를 적기 전에 앱이 닫혔으면 모델 단계부터 잇는다
    #[must_use]
    pub const fn resume(stored: Option<Self>, language_chosen: bool) -> Self {
        match (stored, language_chosen) {
            (_, false) => Self::Language,
            (None, true) => Self::Done,
            (Some(Self::Language), true) => Self::Model,
            (Some(step), true) => step,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Offer, Step};

    const DESKTOP: Offer = Offer {
        permissions: true,
        practice: true,
    };

    #[test]
    fn new_reopened_and_earlier_libraries_resume_at_the_right_step() {
        assert_eq!(Step::resume(None, false), Step::Language);
        assert_eq!(Step::resume(None, true), Step::Done);
        assert_eq!(Step::resume(Some(Step::Model), false), Step::Language);
        assert_eq!(Step::resume(Some(Step::Language), true), Step::Model);
        assert_eq!(
            Step::resume(Some(Step::Permissions), true),
            Step::Permissions
        );
        assert_eq!(Step::resume(Some(Step::Done), true), Step::Done);
    }

    #[test]
    fn steps_the_device_cannot_offer_are_skipped_and_counted_out() {
        assert_eq!(Step::Language.next(DESKTOP), Step::Model);
        assert_eq!(Step::Model.next(DESKTOP), Step::Permissions);
        assert_eq!(Step::Permissions.next(DESKTOP), Step::Practice);
        assert_eq!(Step::Practice.next(DESKTOP), Step::Done);
        assert_eq!(Step::Done.next(DESKTOP), Step::Done);
        assert_eq!(DESKTOP.position(Step::Permissions), Some((3, 4)));
        assert_eq!(DESKTOP.position(Step::Done), None);

        let no_permissions = Offer {
            permissions: false,
            practice: true,
        };
        assert_eq!(Step::Model.next(no_permissions), Step::Practice);
        assert_eq!(no_permissions.position(Step::Practice), Some((3, 3)));
        assert_eq!(Step::Permissions.shown(no_permissions), Step::Practice);

        let phone = Offer {
            permissions: false,
            practice: false,
        };
        assert_eq!(Step::Model.next(phone), Step::Done);
        assert_eq!(Step::Practice.shown(phone), Step::Done);
        assert_eq!(phone.position(Step::Model), Some((2, 2)));
        assert_eq!(Step::Done.shown(phone), Step::Done);
    }

    #[test]
    fn setting_values_round_trip_and_unknown_values_are_rejected() {
        for step in [
            Step::Language,
            Step::Model,
            Step::Permissions,
            Step::Practice,
            Step::Done,
        ] {
            assert_eq!(Step::from_setting(step.setting_value()), Some(step));
            assert_eq!(
                serde_json::to_value(step).unwrap(),
                serde_json::json!(step.setting_value())
            );
        }
        assert_eq!(Step::from_setting("finished"), None);
    }
}
