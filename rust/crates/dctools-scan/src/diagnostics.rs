//! Журнал диагностики сканера: что Windows видит как устройства ввода
//! и последовательные порты. Всё через встроенные средства Windows
//! (PowerShell CIM) и перечисление COM-портов.

use std::process::Command;

/// Запускает PowerShell и возвращает stdout (UTF-8) либо текст ошибки.
fn run_ps(code: &str) -> String {
    let script = format!("[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; {code}");
    let mut command = Command::new("powershell");
    command.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    match command.output() {
        Ok(output) => String::from_utf8_lossy(&output.stdout).trim().to_string(),
        Err(err) => format!("(powershell ошибка: {err})"),
    }
}

/// Таблица Win32_PnPEntity по условию `where`.
fn cim_table(where_clause: &str, props: &[&str]) -> String {
    let cols = props.join(", ");
    let code = format!(
        "Get-CimInstance Win32_PnPEntity -ErrorAction SilentlyContinue \
         | Where-Object {{ {where_clause} }} \
         | Select-Object {cols} \
         | Format-Table -AutoSize | Out-String -Width 4096"
    );
    run_ps(&code)
}

/// Собирает полный журнал диагностики сканера.
#[must_use]
pub fn collect_diagnostic() -> String {
    let mut lines: Vec<String> = Vec::new();
    lines.push("===== ЖУРНАЛ ДИАГНОСТИКИ СКАНЕРА =====".to_string());
    lines.push(format!(
        "Собран: {}",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S")
    ));
    lines.push(format!("Версия: {}", env!("CARGO_PKG_VERSION")));
    lines.push(String::new());

    lines.push("--- 1. COM-порты ---".to_string());
    let ports: Vec<String> = super::available_ports()
        .into_iter()
        .map(|port| port.port_name)
        .collect();
    if ports.is_empty() {
        lines.push("COM-портов не найдено".to_string());
    } else {
        lines.push(ports.join(", "));
    }
    lines.push(String::new());

    lines.push("--- 2. Устройства ввода и HID с VID:PID ---".to_string());
    lines.push(cim_table(
        "$_.DeviceID -match 'VID_'",
        &["Name", "PNPClass", "DeviceID"],
    ));
    lines.push(String::new());

    lines.push("--- 3. Клавиатуры (Win32_Keyboard) ---".to_string());
    lines.push(run_ps(
        "Get-CimInstance Win32_Keyboard -ErrorAction SilentlyContinue \
         | Select-Object Name, DeviceID \
         | Format-Table -AutoSize | Out-String -Width 4096",
    ));
    lines.push(String::new());

    lines.push("--- 4. Все HID-устройства ---".to_string());
    lines.push(cim_table(
        "$_.PNPClass -eq 'HIDClass'",
        &["Name", "DeviceID"],
    ));
    lines.push(String::new());

    lines.push("--- 5. USB-устройства ---".to_string());
    lines.push(cim_table(
        "$_.DeviceID -like 'USB\\\\*' -and $_.Name -notmatch 'концентратор|root hub|Root Hub'",
        &["Name", "PNPClass", "DeviceID"],
    ));
    lines.push(String::new());

    lines.push("--- 6. Статус устройств ввода ---".to_string());
    lines.push(run_ps(
        "Get-CimInstance Win32_PnPEntity -ErrorAction SilentlyContinue \
         | Where-Object { $_.Name -match 'ввод|scanner|сканер|barcode|штрих|HID|Композит' } \
         | Select-Object Name, PNPClass, Status \
         | Format-Table -AutoSize | Out-String -Width 4096",
    ));
    lines.push(String::new());
    lines.push("===== КОНЕЦ ЖУРНАЛА =====".to_string());
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::collect_diagnostic;

    #[test]
    fn report_has_sections() {
        let report = collect_diagnostic();
        assert!(report.starts_with("===== ЖУРНАЛ ДИАГНОСТИКИ СКАНЕРА ====="));
        assert!(report.contains("--- 1. COM-порты ---"));
        assert!(report.contains("--- 6. Статус устройств ввода ---"));
        assert!(report.ends_with("===== КОНЕЦ ЖУРНАЛА ====="));
    }
}
