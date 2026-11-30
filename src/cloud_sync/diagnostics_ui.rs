// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.
use crate::{app::Workspace, settings::tr, ui::ToastKind};
use gpui::*;
use std::path::Path;

use super::diagnostics::{self, Preview};

pub(crate) fn action_title() -> &'static str { tr("导出同步诊断…", "Export Sync Diagnostics…") }

pub(crate) fn settings_title() -> &'static str { tr("iCloud 同步诊断", "iCloud Sync Diagnostics") }
fn failed() -> &'static str { tr("无法导出同步诊断，请重试。", "Couldn’t export sync diagnostics. Try again.") }

fn description(report: &Preview) -> String {
    let hours = diagnostics::HISTORY_HOURS;
    let mut text = crate::localized_format!(
        "文件汇总最近 {hours} 小时的同步记录、待处理计数和文档恢复信息，也可查看重启前保留的记录。请预览后自行决定是否将它交给飞记支持。",
        "This file includes sync activity from the past {hours} hours, including before a restart, plus pending counts and recovery information. Review it before deciding whether to send it to Fei Notes Support.");
    if let Some((uploads, apply)) = report.counts {
        text.push('\n');
        text.push_str(&crate::localized_format!("待上传 {uploads} 条，待应用 {apply} 条", "Pending uploads {uploads} · Waiting to apply {apply}"));
    }
    if let Some(total) = report.recovery_total.filter(|total| *total > 0) {
        text.push('\n');
        text.push_str(&crate::localized_format!("需要恢复的文档：{total}", "Documents needing recovery: {total}"));
    }
    if !report.has_events {
        text.push('\n');
        text.push_str(tr("暂无近期同步记录。", "No recent sync events are available."));
    }
    if let Some(id) = &report.reference {
        text.push('\n');
        text.push_str(&crate::localized_format!("恢复编号 {id}", "Recovery reference {id}"));
    }
    text
}

impl Workspace {
    pub(crate) fn preview_settings_diagnostics(&mut self, cx: &mut Context<Self>) {
        let shared = self.settings_page.shared_sync_scope();
        if let Some(root) = self.settings_sync_root(cx) {
            self.preview_sync_diagnostics(&root, None, shared, cx);
        }
    }

    pub(crate) fn preview_current_diagnostics(&mut self, cx: &mut Context<Self>) {
        let root = self.store.root().to_path_buf();
        let note = (self.view == crate::app::View::Doc).then(|| self.current.clone()).flatten();
        self.preview_sync_diagnostics(&root, note.as_deref(), self.is_shared(), cx);
    }

    fn preview_sync_diagnostics(&mut self, root: &Path, note: Option<&str>, shared: bool, cx: &mut Context<Self>) {
        match diagnostics::preview(root, note, shared, cx) {
            Ok(report) => {
                #[cfg(target_os = "macos")]
                { self.sync_diagnostics = Some(report); cx.notify(); }
                #[cfg(target_os = "ios")]
                present_on_ios(report);
            }
            Err(_) => self.show_toast_kind(ToastKind::Error, failed(), cx),
        }
    }
}

#[cfg(target_os = "ios")]
fn present_on_ios(report: Preview) {
    unsafe extern "C" { fn fei_ios_sync_diagnostics_preview(json: *const std::ffi::c_char); }
    let request = serde_json::json!({
        "title": settings_title(), "description": description(&report), "text": report.text, "name": report.name,
        "done": tr("完成", "Done"), "share": tr("分享或保存文件…", "Share or Save File…"),
        "failure": failed(),
    });
    if let Ok(json) = std::ffi::CString::new(request.to_string()) {
        unsafe { fei_ios_sync_diagnostics_preview(json.as_ptr()); }
    }
}

#[cfg(target_os = "macos")]
impl Workspace {
    fn close_sync_diagnostics(&mut self, cx: &mut Context<Self>) {
        if self.sync_diagnostics_saving { return; }
        self.sync_diagnostics = None;
        cx.notify();
    }

    fn save_sync_diagnostics(&mut self, cx: &mut Context<Self>) {
        let Some(report) = self.sync_diagnostics.as_ref() else { return };
        if self.sync_diagnostics_saving { return; }
        let text = report.text.clone();
        let target = crate::transfer::save_path(&report.name, cx);
        self.sync_diagnostics_saving = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = if let Some(path) = target.await {
                Some(cx.background_executor().spawn(async move { write_export(&path, &text) }).await)
            } else { None };
            let _ = this.update(cx, |w, cx| {
                w.sync_diagnostics_saving = false;
                match result {
                    Some(Ok(())) => {
                        w.close_sync_diagnostics(cx);
                        w.show_toast(tr("已存储同步诊断文件。", "Sync diagnostics file saved."), cx);
                    }
                    Some(Err(_)) => w.show_toast_kind(ToastKind::Error, failed(), cx),
                    None => cx.notify(),
                }
            });
        }).detach();
    }

    pub(crate) fn render_sync_diagnostics(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        use crate::{design::{self, Button, Dialog}, theme::Theme};
        let report = self.sync_diagnostics.as_ref()?;
        let weak = cx.entity().downgrade();
        let viewport = window.viewport_size();
        let dialog = Dialog::new("sync-diagnostics-preview").title(settings_title()).description(description(report))
            .w((viewport.width - px(32.)).min(px(580.))).max_h((viewport.height - px(32.)).min(px(640.)))
            .keys(&self.dialog_focus, move |_, cx| { let _ = weak.update(cx, |w, cx| w.close_sync_diagnostics(cx)); },
                None::<fn(&mut Window, &mut App)>)
            .child(div().id("sync-diagnostics-text").min_h_0().max_h(px(360.)).overflow_y_scroll().p(px(8.))
                .border_1().border_color(Theme::line_divider()).font_family(crate::theme::MONO_FONT)
                .text_size(px(12.)).child(crate::ui::ui_para(report.text.clone())))
            .footer(div().flex().flex_wrap().justify_end().gap(px(8.))
                .child(Button::outline("sync-diagnostics-close").label(tr("关闭", "Close")).disabled(self.sync_diagnostics_saving)
                    .on_click(cx.listener(|w, _, _, cx| w.close_sync_diagnostics(cx))))
                .child(Button::primary("sync-diagnostics-save").label(tr("存储文件…", "Save File…")).relative()
                    .children(crate::devtools::anchor_probe("sync-diagnostics-save"))
                    .disabled(self.sync_diagnostics_saving)
                    .on_click(cx.listener(|w, _, _, cx| w.save_sync_diagnostics(cx)))));
        Some(deferred(design::scrim().id("sync-diagnostics-mask").occlude().child(dialog)).with_priority(23).into_any_element())
    }
}

#[cfg(target_os = "macos")]
pub(super) fn write_export(path: &Path, text: &str) -> std::io::Result<()> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    let mut temp = path.as_os_str().to_os_string();
    temp.push(format!(".{}.tmp", uuid::Uuid::new_v4()));
    let temp = std::path::PathBuf::from(temp);
    let mut file = std::fs::OpenOptions::new().create_new(true).write(true).mode(0o600).open(&temp)?;
    let written = file.write_all(text.as_bytes()).and_then(|()| file.sync_all());
    drop(file);
    let result = written.and_then(|()| std::fs::rename(&temp, path));
    if result.is_err() { let _ = std::fs::remove_file(temp); }
    result
}
