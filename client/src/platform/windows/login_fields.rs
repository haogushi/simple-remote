//! 登录表单选择规则可用合成控件回归，不访问任何真实桌面或密码。
use anyhow::{Result, ensure};
// 仅保留选择控件所需类型，不包含值或 Windows 句柄。
#[derive(Clone, Copy)]
pub(super) enum Kind {
    // Windows 用户名或密码输入框。
    Edit,
    // Windows 登录提交按钮。
    Button,
    // 当前登录用户的可见名称用于密码单字段界面的账户核验。
    Text,
    // 标签、容器及其他控件均不可用于凭据输入。
    Other,
}
// 字段名称是无密码内容的可访问性标签。
pub(super) struct Field {
    // 控件类别必须由系统 UIA 提供。
    pub kind: Kind,
    // 只操作真实可用控件。
    pub enabled: bool,
    // 离屏和隐藏的候选表单不能授权输入。
    pub visible: bool,
    // PIN 也可能标记为密码，必须同时检查准确标签。
    pub password: bool,
    // 未识别语言、OTP 和密码更改字段保持手动处理。
    pub name: String,
}
// 索引只用于同一批已经核验进程身份的原生元素。
pub(super) struct Form {
    // 恰好一个明确密码字段。
    pub password: usize,
    // 锁屏原用户可能不显示可编辑用户名。
    pub username: Option<usize>,
    // 恰好一个明确系统登录提交按钮。
    pub submit: usize,
}
// 任何歧义都拒绝输入，不用第一个匹配项猜测。
pub(super) fn choose(fields: &[Field]) -> Result<Option<Form>> {
    // 统计所有掩码框，排除密码更改、多用户和多因素表单。
    let mut masked = None;
    let mut username = None;
    let mut submit = None;
    for (index, field) in fields
        .iter()
        .enumerate()
        .filter(|(_, value)| value.enabled && value.visible)
    {
        match field.kind {
            Kind::Edit if field.password => {
                ensure!(
                    masked.replace(index).is_none(),
                    "登录界面存在多个保密字段，拒绝自动输入"
                );
            }
            Kind::Edit
                if matches!(
                    field.name.trim(),
                    "用户名" | "用户名或电子邮件地址" | "User name" | "Username" | "Email address"
                ) =>
            {
                ensure!(username.replace(index).is_none(), "登录用户名控件不唯一");
            }
            Kind::Button
                if matches!(
                    field.name.trim(),
                    "提交" | "登录" | "登入" | "Submit" | "Sign in" | "Log in"
                ) =>
            {
                ensure!(submit.replace(index).is_none(), "登录提交控件不唯一");
            }
            _ => {}
        }
    }
    // 未知掩码标签不能把 Windows 账户密码填到 PIN 或验证码框。
    let Some(password) = masked
        .filter(|index| matches!(fields[*index].name.trim(), "密码" | "Password" | "password"))
    else {
        return Ok(None);
    };
    // 控件仍在构建时等待下一次轮询，不使用全局 Enter 代替按钮。
    Ok(submit.map(|submit| Form {
        password,
        username,
        submit,
    }))
}
// 无用户名输入框时必须确认原会话所有者和可见账户标签，不能猜测当前选中的用户。
pub(super) fn confirms_account(
    fields: &[Field],
    form: &Form,
    owner_present: bool,
    username: &str,
    account: &str,
) -> bool {
    // 显式用户名框会由调用者写入并回读校验，开机未登录也可以使用。
    form.username.is_some()
        || (owner_present
            && fields.iter().any(|field| {
                matches!(field.kind, Kind::Text)
                    && field.visible
                    && field.enabled
                    && (field.name.eq_ignore_ascii_case(username)
                        || field.name.eq_ignore_ascii_case(account))
            }))
}

// 登录选择回归覆盖有害歧义，不用真实 UIA 或系统凭据替代安全测试。
#[cfg(test)]
mod tests {
    // 字段名称和类型都为合成数据。
    use super::*;
    fn field(kind: Kind, name: &str, password: bool) -> Field {
        Field {
            kind,
            enabled: true,
            visible: true,
            password,
            name: name.into(),
        }
    }
    // 中英文普通密码登录和锁屏原用户均可识别。
    #[test]
    fn identifies_password_login_and_optional_username() -> Result<()> {
        for (password, submit) in [("密码", "提交"), ("Password", "Sign in")] {
            let mut fields = vec![
                field(Kind::Edit, password, true),
                field(Kind::Button, submit, false),
            ];
            let form = choose(&fields)?.ok_or_else(|| anyhow::anyhow!("普通登录未识别"))?;
            assert_eq!((form.password, form.username, form.submit), (0, None, 1));
            fields.push(field(Kind::Edit, "User name", false));
            assert_eq!(choose(&fields)?.and_then(|v| v.username), Some(2));
        }
        Ok(())
    }
    // PIN、OTP、新密码和无掩码标志的文本框均不能接收 Windows 账户密码。
    #[test]
    fn rejects_pin_otp_new_password_and_unprotected_text() -> Result<()> {
        for (name, protected) in [
            ("PIN", true),
            ("验证码", true),
            ("New password", true),
            ("Password", false),
            ("未知密码控件", true),
        ] {
            assert!(
                choose(&[
                    field(Kind::Edit, name, protected),
                    field(Kind::Button, "Submit", false)
                ])?
                .is_none()
            );
        }
        // 同名文字标签也不能冒充密码输入框。
        assert!(
            choose(&[
                field(Kind::Other, "Password", true),
                field(Kind::Button, "Submit", false)
            ])?
            .is_none()
        );
        Ok(())
    }
    // 多个保密字段或提交按钮必须拒绝，不能落到任意第一个候选项。
    #[test]
    fn rejects_ambiguous_and_hidden_forms() -> Result<()> {
        let mut fields = vec![
            field(Kind::Edit, "Password", true),
            field(Kind::Button, "Submit", false),
        ];
        fields.push(field(Kind::Edit, "New password", true));
        assert!(choose(&fields).is_err());
        fields.pop();
        fields.push(field(Kind::Button, "Sign in", false));
        assert!(choose(&fields).is_err());
        fields.pop();
        fields[0].visible = false;
        assert!(choose(&fields)?.is_none());
        fields[0].visible = true;
        fields[1].enabled = false;
        assert!(choose(&fields)?.is_none());
        Ok(())
    }
    // 仅密码框时，WTS 原用户和屏幕可见账户名称必须同时匹配。
    #[test]
    fn password_only_form_requires_visible_matching_owner() -> Result<()> {
        let mut fields = vec![
            field(Kind::Edit, "Password", true),
            field(Kind::Button, "Submit", false),
        ];
        let form = choose(&fields)?.ok_or_else(|| anyhow::anyhow!("缺少合成表单"))?;
        assert!(!confirms_account(
            &fields,
            &form,
            true,
            "Administrator",
            "HOST\\Administrator"
        ));
        fields.push(field(Kind::Text, "OtherUser", false));
        assert!(!confirms_account(
            &fields,
            &form,
            true,
            "Administrator",
            "HOST\\Administrator"
        ));
        fields.push(field(Kind::Text, "Administrator", false));
        assert!(confirms_account(
            &fields,
            &form,
            true,
            "Administrator",
            "HOST\\Administrator"
        ));
        assert!(!confirms_account(
            &fields,
            &form,
            false,
            "Administrator",
            "HOST\\Administrator"
        ));
        Ok(())
    }
}
