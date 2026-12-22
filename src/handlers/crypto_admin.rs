//! Owner/admin screen for crypto top-ups: the Buy Coin rate, the package list
//! and the invoices that need a human decision (held or underpaid).
//!
//! The rate and the packages are owner-only, because they set what a deposit is
//! worth. A manual credit is owner-only for the same reason. Admins can read the
//! review list. Every money action is written to the audit log by the caller.
use serde_json::{json, Value};

use crate::crypto;
use crate::handlers::crypto_pay;
use crate::keyboards::{back_keyboard, btn, ib};
use crate::telegram::Ctx;
use crate::ui::html_escape as esc;

const RATE_KEY: &str = "crypto_points_per_usd";
const PACKAGES_KEY: &str = "crypto_packages_usd";
const MAX_POINTS: i64 = 1_000_000_000;

fn clear_state(ctx: &Ctx) {
    let mut session = ctx.app.session(ctx.user_id);
    session.state = None;
    ctx.app.save_session(ctx.user_id, session);
}

fn set_state(ctx: &Ctx, state: &str) {
    let mut session = ctx.app.session(ctx.user_id);
    session.state = Some(state.to_string());
    ctx.app.save_session(ctx.user_id, session);
}

async fn edit(ctx: &Ctx, text: &str, markup: Option<&Value>) {
    if let Err(err) = ctx
        .app
        .tg
        .edit_text(&json!(ctx.chat_id), ctx.message_id, text, markup)
        .await
    {
        if !err.is_not_modified() {
            ctx.reply_markup(text, markup).await;
        }
    }
}

fn packages_text(packages: &[i64]) -> String {
    if packages.is_empty() {
        "—".to_string()
    } else {
        packages
            .iter()
            .map(|cents| format!("${}", crypto::price_usd(*cents)))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

fn panel_rows(owner: bool) -> Vec<Vec<Value>> {
    let mut rows: Vec<Vec<Value>> = Vec::new();
    if owner {
        rows.push(vec![
            btn("✏️ Rate", "adm:crypto_rate"),
            btn("💳 Packages", "adm:crypto_packages"),
        ]);
    }
    rows.push(vec![btn("📋 Held / underpaid", "adm:crypto_invoices")]);
    if owner {
        rows.push(vec![btn("🗂 History", "adm:crypto_history")]);
    }
    rows.push(vec![btn("⬅️ Admin panel", "adm:home")]);
    rows
}

async fn show_panel(ctx: &Ctx) {
    let app = &ctx.app;
    let db = &app.db;
    let rate = crypto_pay::points_per_usd(app);
    let packages = crypto_pay::packages(app);
    let open = db.open_crypto_invoices(200).len();
    let review = db.review_crypto_invoices(50).len();
    let text = format!(
        "₿ <b>Crypto top-up / شارژ کریپتو</b>\n\n\
         🪙 Rate / نرخ: <b>{rate}</b> Buy Coin per $1\n\
         💳 Packages / بسته‌ها: <b>{}</b>\n\
         🔌 Provider / ارائه‌دهنده: <b>{}</b>\n\
         ⏳ Open invoices / فاکتور باز: <b>{open}</b>\n\
         🧾 Needs review / نیاز به بررسی: <b>{review}</b>\n\n\
         A deposit is credited only when the provider reports it as paid. \
         / شارژ فقط پس از تأیید ارائه‌دهنده انجام می‌شود.",
        packages_text(&packages),
        if crypto::enabled(&app.settings) {
            "configured / تنظیم شده"
        } else {
            "not configured / تنظیم نشده"
        }
    );
    edit(
        ctx,
        &text,
        Some(&json!({"inline_keyboard": panel_rows(ctx.is_owner())})),
    )
    .await;
}

async fn show_invoices(ctx: &Ctx) {
    let invoices = ctx.app.db.review_crypto_invoices(20);
    let mut rows: Vec<Vec<Value>> = Vec::new();
    let mut lines = vec!["🧾 <b>Held / underpaid invoices</b>\n".to_string()];
    if invoices.is_empty() {
        lines.push("<i>Nothing needs review. / موردی برای بررسی نیست.</i>".into());
    }
    let rate = crypto_pay::points_per_usd(&ctx.app);
    for invoice in &invoices {
        let price = crypto::price_usd(invoice.price_cents);
        let icon = if invoice.status == "held" {
            "🔒"
        } else {
            "⚠️"
        };
        lines.push(format!(
            "{icon} <code>{}</code> · <b>${price}</b> · user <code>{}</code>",
            esc(&invoice.reference),
            invoice.user_id
        ));
        let label: String = format!("{icon} ${price} · {}", invoice.reference)
            .chars()
            .take(60)
            .collect();
        rows.push(vec![btn(
            &label,
            &format!("adm:crypto_inv:{}", invoice.reference),
        )]);
    }
    if let Some(hint) = invoices.first() {
        // A short reminder of what the invoice should be worth.
        let suggested = (hint.price_cents as f64 / 100.0 * rate as f64).floor() as i64;
        lines.push(format!(
            "\nSuggested credit for a full ${}: <b>{suggested}</b> Buy Coin.",
            crypto::price_usd(hint.price_cents)
        ));
    }
    rows.push(vec![btn("⬅️ Crypto", "adm:crypto")]);
    edit(
        ctx,
        &lines.join("\n"),
        Some(&json!({"inline_keyboard": rows})),
    )
    .await;
}

const HISTORY_PAGE: i64 = 10;

fn short_date(iso: &str) -> String {
    iso.chars().take(16).collect::<String>().replace('T', " ")
}

/// Closed invoices: the ones that were credited and the ones support rejected.
async fn show_history(ctx: &Ctx, offset: i64) {
    if !ctx.is_owner() {
        ctx.answer(Some("Only the owner can read the history."), true)
            .await;
        return;
    }
    let db = &ctx.app.db;
    let offset = offset.max(0);
    let total = db.crypto_history_count();
    let invoices = db.crypto_invoice_history(HISTORY_PAGE, offset);
    let mut lines = vec![format!(
        "🗂 <b>Invoice history / تاریخچهٔ فاکتورها</b>\n\n📦 Closed / بسته‌شده: <b>{total}</b>"
    )];
    if invoices.is_empty() {
        lines.push("\n<i>No closed invoice yet. / هنوز فاکتوری بسته نشده است.</i>".into());
    }
    for invoice in &invoices {
        let icon = if invoice.status == "credited" {
            "✅"
        } else {
            "❌"
        };
        lines.push(format!(
            "\n{icon} <code>{}</code> · <b>${}</b> · user <code>{}</code>\n🪙 {} Buy Coin · 🕒 <code>{}</code>",
            esc(&invoice.reference),
            crypto::price_usd(invoice.price_cents),
            invoice.user_id,
            invoice.credited_points,
            esc(&short_date(&invoice.created_at))
        ));
    }
    let mut rows: Vec<Vec<Value>> = Vec::new();
    let mut nav: Vec<Value> = Vec::new();
    if offset > 0 {
        nav.push(btn(
            "◀️ Newer",
            &format!("adm:crypto_history:{}", (offset - HISTORY_PAGE).max(0)),
        ));
    }
    if offset + HISTORY_PAGE < total {
        nav.push(btn(
            "Older ▶️",
            &format!("adm:crypto_history:{}", offset + HISTORY_PAGE),
        ));
    }
    if !nav.is_empty() {
        rows.push(nav);
    }
    for invoice in &invoices {
        let label: String = format!(
            "🔍 ${} · {}",
            crypto::price_usd(invoice.price_cents),
            invoice.reference
        )
        .chars()
        .take(60)
        .collect();
        rows.push(vec![btn(
            &label,
            &format!("adm:crypto_inv:{}", invoice.reference),
        )]);
    }
    rows.push(vec![btn("⬅️ Crypto", "adm:crypto")]);
    edit(
        ctx,
        &lines.join("\n"),
        Some(&json!({"inline_keyboard": rows})),
    )
    .await;
}

async fn show_invoice(ctx: &Ctx, reference: &str) {
    let Some(invoice) = ctx.app.db.crypto_invoice(reference) else {
        edit(
            ctx,
            "That invoice no longer exists. / این فاکتور وجود ندارد.",
            Some(&back_keyboard()),
        )
        .await;
        return;
    };
    let text = format!(
        "🧾 <b>Invoice</b> <code>{}</code>\n\n\
         👤 User / کاربر: <code>{}</code>\n\
         💳 Price / قیمت: <b>${}</b>\n\
         🪙 Invoiced amount / مبلغ فاکتور: <b>{}</b> <b>{}</b>\n\
         📍 Address / آدرس: <code>{}</code>\n\
         🆔 Provider payment: <code>{}</code>\n\
         📌 Status / وضعیت: <b>{}</b>\n\
         🪙 Credited / شارژشده: <b>{}</b>\n\
         🕒 Created / ایجاد: <code>{}</code>\n\
         ⏳ Expires / انقضا: <code>{}</code>",
        esc(&invoice.reference),
        invoice.user_id,
        crypto::price_usd(invoice.price_cents),
        esc(&invoice.pay_amount),
        esc(&invoice.pay_currency).to_uppercase(),
        esc(&invoice.pay_address),
        esc(&invoice.provider_payment_id),
        esc(&invoice.status),
        invoice.credited_points,
        esc(&invoice
            .created_at
            .chars()
            .take(16)
            .collect::<String>()
            .replace('T', " ")),
        esc(&invoice
            .expires_at
            .chars()
            .take(16)
            .collect::<String>()
            .replace('T', " ")),
    );
    let mut rows: Vec<Vec<Value>> = Vec::new();
    if ctx.is_owner() && invoice.status != "credited" {
        rows.push(vec![
            ib(
                "✅ Credit manually",
                Some("success"),
                &[(
                    "callback_data",
                    json!(format!("adm:crypto_credit:{}", invoice.reference)),
                )],
            ),
            ib(
                "❌ Reject",
                Some("danger"),
                &[(
                    "callback_data",
                    json!(format!("adm:crypto_reject:{}", invoice.reference)),
                )],
            ),
        ]);
    }
    rows.push(vec![btn("⬅️ Held / underpaid", "adm:crypto_invoices")]);
    if ctx.is_owner() && invoice.status == "credited" {
        rows[0].insert(1, btn("🗂 History", "adm:crypto_history"));
    }
    edit(ctx, &text, Some(&json!({"inline_keyboard": rows}))).await;
}

pub async fn on_callback(ctx: &Ctx, action: &str, arg: &str) {
    if !ctx.is_admin() {
        return;
    }
    let owner = ctx.is_owner();
    match action {
        "crypto" => show_panel(ctx).await,
        "crypto_rate" => {
            if !owner {
                ctx.answer(Some("Only the owner can change the rate."), true)
                    .await;
                return;
            }
            // The admin dispatcher already wrote this action to the audit log.
            set_state(ctx, "crypto_rate");
            edit(
                ctx,
                &format!(
                    "✏️ <b>Buy Coin per $1</b>\nSend a whole number from 1 to 1,000,000.\nCurrent: <b>{}</b>\n\nSend /cancel to abort.",
                    crypto_pay::points_per_usd(&ctx.app)
                ),
                Some(&back_keyboard()),
            )
            .await;
        }
        "crypto_packages" => {
            if !owner {
                ctx.answer(Some("Only the owner can change packages."), true)
                    .await;
                return;
            }
            set_state(ctx, "crypto_packages");
            edit(
                ctx,
                &format!(
                    "💳 <b>Deposit packages</b>\nSend up to 6 prices in US dollars, separated by commas, for example <code>5,10,25,50</code>.\nEach price must be between $1 and $1000.\nCurrent: <b>{}</b>\n\nSend /cancel to abort.",
                    packages_text(&crypto_pay::packages(&ctx.app))
                ),
                Some(&back_keyboard()),
            )
            .await;
        }
        "crypto_invoices" => show_invoices(ctx).await,
        "crypto_history" => show_history(ctx, arg.trim().parse().unwrap_or(0)).await,
        "crypto_inv" => show_invoice(ctx, arg).await,
        "crypto_credit" => {
            if !owner {
                ctx.answer(Some("Only the owner can credit an invoice."), true)
                    .await;
                return;
            }
            if ctx.app.db.crypto_invoice(arg).is_none() {
                edit(
                    ctx,
                    "That invoice no longer exists.",
                    Some(&back_keyboard()),
                )
                .await;
                return;
            }
            set_state(ctx, &format!("crypto_credit:{arg}"));
            edit(
                ctx,
                "✅ <b>Manual credit</b>\nSend the number of Buy Coin to add. The invoice can be credited only once.\n\nSend /cancel to abort.",
                Some(&back_keyboard()),
            )
            .await;
        }
        "crypto_reject" => {
            if !owner {
                ctx.answer(Some("Only the owner can reject an invoice."), true)
                    .await;
                return;
            }
            // The status column only allows the fixed set of states; a manual
            // rejection closes the invoice as failed, so it never settles.
            let rejected = ctx.app.db.set_crypto_invoice_status(arg, "failed");
            edit(
                ctx,
                if rejected {
                    "❌ Invoice rejected. It cannot be credited any more."
                } else {
                    "That invoice was already credited or does not exist."
                },
                Some(&json!({"inline_keyboard": [[btn(
                    "⬅️ Crypto",
                    "adm:crypto"
                )]]})),
            )
            .await;
        }
        _ => show_panel(ctx).await,
    }
}

pub async fn handle_state(ctx: &Ctx, state: &str) {
    let app = &ctx.app;
    let text = ctx.text.trim().to_string();

    if state == "crypto_rate" {
        if !ctx.is_owner() {
            clear_state(ctx);
            return;
        }
        let rate = text.parse::<i64>().unwrap_or(0);
        if !(1..=1_000_000).contains(&rate) {
            ctx.reply("Send a whole number from 1 to 1,000,000, or /cancel.")
                .await;
            return;
        }
        app.db.set_setting(RATE_KEY, &rate.to_string());
        clear_state(ctx);
        ctx.reply_markup(
            &format!("✅ New rate: <b>{rate}</b> Buy Coin per $1."),
            Some(&back_keyboard()),
        )
        .await;
        return;
    }

    if state == "crypto_packages" {
        if !ctx.is_owner() {
            clear_state(ctx);
            return;
        }
        let packages = crypto::parse_packages(&text);
        if packages.is_empty() {
            ctx.reply("No usable price. Send up to 6 numbers between 1 and 1000, or /cancel.")
                .await;
            return;
        }
        let value = packages
            .iter()
            .map(|cents| crypto::price_usd(*cents))
            .collect::<Vec<_>>()
            .join(",");
        app.db.set_setting(PACKAGES_KEY, &value);
        clear_state(ctx);
        ctx.reply_markup(
            &format!("✅ Packages saved: <b>{}</b>", packages_text(&packages)),
            Some(&back_keyboard()),
        )
        .await;
        return;
    }

    if let Some(reference) = state.strip_prefix("crypto_credit:") {
        if !ctx.is_owner() {
            clear_state(ctx);
            return;
        }
        let points = text.parse::<i64>().unwrap_or(0);
        if !(1..=MAX_POINTS).contains(&points) {
            ctx.reply("Send a whole number from 1 to 1,000,000,000, or /cancel.")
                .await;
            return;
        }
        match app.db.credit_crypto_invoice(reference, points) {
            Ok(Some((user_id, balance))) => {
                clear_state(ctx);
                app.db
                    .log_action(ctx.user_id, "adm:crypto_manual_credit", reference);
                log::info!("Invoice {reference} credited manually ({points} Buy Coin)");
                let text = format!(
                    "✅ Credited <b>{points}</b> Buy Coin to <code>{user_id}</code>. New balance: <b>{balance}</b>."
                );
                let _ = app.tg.send_message(&json!(user_id), &text, None).await;
                ctx.reply_markup(&text, Some(&back_keyboard())).await;
            }
            Ok(None) => {
                clear_state(ctx);
                ctx.reply_markup(
                    "Could not credit this invoice. It may be credited already, rejected, or its owner is banned.",
                    Some(&back_keyboard()),
                )
                .await;
            }
            Err(error) => {
                clear_state(ctx);
                log::error!("Manual crypto credit failed for {reference}: {error}");
                ctx.reply_markup("The credit failed. Check the logs.", Some(&back_keyboard()))
                    .await;
            }
        }
    }
}
