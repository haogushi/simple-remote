//! 六位设备码作为默认格式，同时兼容已有九位设备的登记和连接。

// 服务端与客户端共用校验，避免输入可连接但节点拒绝登记。
pub fn valid_device_code(value: &str) -> bool {
    // 仅允许固定长度的 ASCII 数字，禁止空白、Unicode 数字和超长输入。
    matches!(value.len(), 6 | 9) && value.bytes().all(|byte| byte.is_ascii_digit())
}

// 格式边界决定节点是否接受设备，必须覆盖旧码兼容与非 ASCII 拒绝。
#[cfg(test)]
mod tests {
    // 直接使用生产校验入口。
    use super::valid_device_code;
    // 六位新码和九位旧码均可登记，其他格式不得绕过校验。
    #[test]
    fn accepts_current_and_legacy_codes_only() {
        // 六位及九位均支持数字零，格式校验不改变已有身份。
        for code in ["123456", "000001", "123456789"] {
            // 有效设备不能被节点拒绝。
            assert!(valid_device_code(code));
        }
        // 空码、截断、超长、字母、空白及 Unicode 数字均拒绝。
        for code in [
            "",
            "12345",
            "1234567",
            "12345678",
            "1234567890",
            "12345a",
            "12345 ",
            "１２３４５６",
        ] {
            // 输入和节点共享同样的拒绝边界。
            assert!(!valid_device_code(code));
        }
    }
}
