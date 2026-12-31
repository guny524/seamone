//! 운영체제가 앱에 주는 권한과 사용자가 그 권한을 켜는 시스템 설정 화면

use serde::{Deserialize, Serialize};

/// 사용자가 시스템 설정에서 켜야 앱이 쓸 수 있는 권한
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// 마이크로 녹음하는 권한
    Microphone,
    /// 다른 앱의 입력칸에 받아쓴 글을 넣는 손쉬운 사용 권한
    Accessibility,
}

/// 시스템 설정에서 열 권한 화면
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenSettingsArgs {
    pub permission: Permission,
}

/// 권한 하나의 지금 상태, 읽기만 하고 운영체제의 묻는 창을 띄우지 않는다
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    /// 허용됐다
    Granted,
    /// 아직 묻지 않았다, 처음 쓸 때 운영체제가 묻는다
    NotAsked,
    /// 거절됐거나 아직 켜지 않았다, 시스템 설정에서 켠다
    Denied,
    /// 이 운영체제에는 이 권한을 켜는 곳이 없다
    Unsupported,
}

/// 첫 실행과 설정 화면이 보이는 마이크와 손쉬운 사용 권한
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Permissions {
    pub microphone: Access,
    pub accessibility: Access,
}

impl Permissions {
    /// 둘 다 켜는 곳이 없는 운영체제에서는 첫 실행의 권한 단계를 건너뛴다
    #[must_use]
    pub const fn needs_step(self) -> bool {
        !matches!(
            (self.microphone, self.accessibility),
            (Access::Unsupported, Access::Unsupported)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Access, OpenSettingsArgs, Permission, Permissions};

    #[test]
    fn the_permission_step_is_skipped_only_when_neither_permission_can_be_turned_on() {
        let both = |microphone, accessibility| Permissions {
            microphone,
            accessibility,
        };
        assert!(!both(Access::Unsupported, Access::Unsupported).needs_step());
        assert!(both(Access::Granted, Access::Unsupported).needs_step());
        assert!(both(Access::Unsupported, Access::Denied).needs_step());
        assert_eq!(
            serde_json::to_value(both(Access::NotAsked, Access::Granted)).unwrap(),
            serde_json::json!({"microphone": "not_asked", "accessibility": "granted"})
        );
    }

    #[test]
    fn the_settings_request_names_the_permission_in_snake_case() {
        let args = OpenSettingsArgs {
            permission: Permission::Accessibility,
        };
        assert_eq!(
            serde_json::to_value(args).unwrap(),
            serde_json::json!({"permission": "accessibility"})
        );
        assert_eq!(
            serde_json::from_value::<OpenSettingsArgs>(
                serde_json::json!({"permission": "microphone"})
            )
            .unwrap()
            .permission,
            Permission::Microphone
        );
    }
}
