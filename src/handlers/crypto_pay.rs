//! Crypto top-up flow: packages, invoices, payment checks and the poller that
//! settles paid invoices.
use std::time::Duration;

use serde_json::json;

use crate::app::SharedApp;
use crate::crypto::{self, PaymentStatus};
use crate::db::CryptoInvoice;
use crate::i18n::{fill, t};
use crate::keyboards::{crypto_invoice_keyboard, crypto_packages_keyboard};
use crate::telegram::Ctx;
use crate::ui::html_escape;

/// Buy Coin per one US dollar. Set by the owner with the
/// `crypto_points_per_usd` setting, and clamped so a typo cannot mint points.
pub fn points_per_usd(app: &crate::app::App) -> i64 {
    app.db
        .get_setting("crypto_points_per_usd", "100")
        .trim()
        .parse::<i64>()
        .unwrap_or(100)
        .clamp(1, 1_000_000)
}

pub fn packages(app: &crate::app::App) -> Vec<i64> {
    crypto::parse_packages(&app.db.get_setting("crypto_packages_usd", "5,10,25,50"))
}

fn new_reference(user_id: i64) -> String {
    use ring::rand::SecureRandom;
    let rng = ring::rand::SystemRandom::new();
    let mut bytes = [0u8; 12];
    let _ = rng.fill(&mut bytes);
    format!("pp-{user_id}-{}", hex::encode(bytes))
}

fn expires_at() -> String {
    (chrono::Utc::now() + chrono::Duration::minutes(crypto::TTL_MINUTES))
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}

fn is_expired(value: &str) -> bool {
    chrono::DateTime::parse_from_rfc3339(value)
        .map(|at| at.with_timezone(&chrono::Utc) < chrono::Utc::now())
        .unwrap_or(false)
}

/// Expected Buy Coin for a package or invoice at the current rate. Matches the
/// package button label and the credit ceiling in `crypto::points_for_payment`.
pub fn expected_points(price_cents: i64, rate: i64) -> i64 {
    (price_cents as f64 / 100.0 * rate as f64).floor() as i64
}

/// Why an invoice could not be created. Shared by the Telegram flow and the
/// Mini App API so both apply the same package, cooldown and open-invoice rules.
pub enum InvoiceError {
    Unavailable,
    InvalidAmount,
    Cooldown { seconds: i64 },
    OpenLimit { count: i64 },
    Provider,
    Storage,
}

/// Create one deposit invoice for a user after checking the enabled setting,
/// the server-side package list, the per-user cooldown and the open-invoice
/// cap. The price is never taken from a request body without this whitelist.
pub async fn create_invoice(
    app: &crate::app::App,
    user_id: i64,
    price_cents: i64,
) -> Result<CryptoInvoice, InvoiceError> {
    if !crypto::enabled(&app.settings) {
        return Err(InvoiceError::Unavailable);
    }
    if !packages(app).contains(&price_cents) {
        return Err(InvoiceError::InvalidAmount);
    }
    if let Some(last) = app.db.last_crypto_invoice_at(user_id) {
        if let Ok(at) = chrono::DateTime::parse_from_rfc3339(&last) {
            let elapsed = chrono::Utc::now().signed_duration_since(at.with_timezone(&chrono::Utc));
            let wait = crypto::CREATE_COOLDOWN_SECONDS - elapsed.num_seconds();
            if wait > 0 {
                return Err(InvoiceError::Cooldown { seconds: wait });
            }
        }
    }
    let open_count = app.db.open_crypto_invoices_for_user(user_id);
    if open_count >= crypto::MAX_OPEN_INVOICES {
        return Err(InvoiceError::OpenLimit { count: open_count });
    }

    let reference = new_reference(user_id);
    let expires = expires_at();
    if let Err(error) = app.db.create_crypto_invoice(
        user_id,
        &reference,
        price_cents,
        &app.settings.crypto_pay_currency,
        &expires,
    ) {
        log::error!("Cannot store crypto invoice: {error}");
        return Err(InvoiceError::Storage);
    }

    let payment = match crypto::create_payment(
        &app.settings,
        &reference,
        price_cents,
        "NUM BOT Buy Coin top-up",
    )
    .await
    {
        Ok(payment) => payment,
        Err(error) => {
            log::warn!("Crypto invoice {reference} was not created: {error}");
            app.db.set_crypto_invoice_status(&reference, "failed");
            return Err(InvoiceError::Provider);
        }
    };
    if !app.db.attach_crypto_payment(
        &reference,
        &payment.payment_id,
        &payment.pay_address,
        &payment.pay_amount,
    ) {
        log::error!("Cannot attach the provider payment to invoice {reference}");
        app.db.set_crypto_invoice_status(&reference, "failed");
        return Err(InvoiceError::Storage);
    }
    app.db
        .crypto_invoice(&reference)
        .ok_or(InvoiceError::Storage)
}

pub async fn open(ctx: &Ctx) {
    let lang = ctx.app.lang_of(ctx.user_id);
    if !crypto::enabled(&ctx.app.settings) {
        ctx.reply(&t(lang.as_deref(), "crypto_unavailable")).await;
        return;
    }
    let packages = packages(&ctx.app);
    if packages.is_empty() {
        ctx.reply(&t(lang.as_deref(), "crypto_unavailable")).await;
        return;
    }
    let rate = points_per_usd(&ctx.app);
    let text = fill(
        &t(lang.as_deref(), "crypto_title"),
        &[("rate", rate.to_string())],
    );
    let markup = crypto_packages_keyboard(&packages, lang.as_deref(), rate);
    ctx.reply_markup(&text, Some(&markup)).await;
}

fn invoice_card(ctx: &Ctx, lang: Option<&str>, invoice: &CryptoInvoice) -> String {
    let rate = points_per_usd(&ctx.app);
    let points = expected_points(invoice.price_cents, rate);
    fill(
        &t(lang, "crypto_invoice"),
        &[
            ("amount", html_escape(&invoice.pay_amount)),
            ("asset", html_escape(&invoice.pay_currency).to_uppercase()),
            ("address", html_escape(&invoice.pay_address)),
            ("points", points.to_string()),
            ("reference", html_escape(&invoice.reference)),
            (
                "expires",
                html_escape(
                    &invoice
                        .expires_at
                        .chars()
                        .take(16)
                        .collect::<String>()
                        .replace('T', " "),
                ),
            ),
        ],
    )
}

async fn create(ctx: &Ctx, lang: Option<&str>, amount: &str) {
    let app = &ctx.app;
    let price_cents = amount.parse::<i64>().unwrap_or(0);
    match create_invoice(app, ctx.user_id, price_cents).await {
        Ok(invoice) => {
            ctx.answer(None, false).await;
            let text = invoice_card(ctx, lang, &invoice);
            let markup = crypto_invoice_keyboard(lang, &invoice.reference, &invoice.pay_address);
            ctx.reply_markup(&text, Some(&markup)).await;
        }
        Err(InvoiceError::Cooldown { seconds }) => {
            let text = fill(
                &t(lang, "crypto_cooldown"),
                &[("seconds", seconds.to_string())],
            );
            ctx.answer(Some(&text), true).await;
        }
        Err(InvoiceError::OpenLimit { count }) => {
            let text = fill(
                &t(lang, "crypto_open_limit"),
                &[("count", count.to_string())],
            );
            ctx.answer(Some(&text), true).await;
        }
        Err(InvoiceError::Provider) => {
            ctx.answer(Some(&t(lang, "crypto_create_failed")), true)
                .await;
            let markup = crypto_packages_keyboard(&packages(app), lang, points_per_usd(app));
            ctx.reply_markup(&t(lang, "crypto_create_failed"), Some(&markup))
                .await;
        }
        Err(_) => {
            ctx.answer(Some(&t(lang, "crypto_create_failed")), true)
                .await;
        }
    }
}

async fn check(ctx: &Ctx, lang: Option<&str>, reference: &str) {
    let app = &ctx.app;
    let Some(invoice) = app.db.crypto_invoice(reference) else {
        ctx.answer(Some(&t(lang, "crypto_expired")), true).await;
        return;
    };
    // One invoice belongs to one user. Anyone else gets the same answer as a
    // missing reference, so invoice ids cannot be probed.
    if invoice.user_id != ctx.user_id {
        ctx.answer(Some(&t(lang, "crypto_expired")), true).await;
        return;
    }
    if invoice.status == "credited" {
        let balance = app.db.get_user(ctx.user_id).map(|u| u.points).unwrap_or(0);
        let text = fill(
            &t(lang, "crypto_already_credited"),
            &[("balance", balance.to_string())],
        );
        ctx.reply(&text).await;
        return;
    }
    if is_expired(&invoice.expires_at) || invoice.status == "expired" {
        app.db.set_crypto_invoice_status(&reference, "expired");
        ctx.reply(&t(lang, "crypto_expired")).await;
        return;
    }
    if invoice.provider_payment_id.is_empty() {
        ctx.reply(&t(lang, "crypto_waiting")).await;
        return;
    }
    match crypto::fetch_payment_status(&app.settings, &invoice.provider_payment_id).await {
        Ok(status) => {
            if settle_invoice(app, &invoice, &status).await.is_none() {
                let markup =
                    crypto_invoice_keyboard(lang, &invoice.reference, &invoice.pay_address);
                ctx.reply_markup(&t(lang, "crypto_waiting"), Some(&markup))
                    .await;
            }
        }
        Err(error) => {
            log::warn!("Crypto status check failed for {reference}: {error}");
            ctx.answer(Some(&t(lang, "crypto_waiting")), true).await;
        }
    }
}

/// Apply one provider status to an invoice. Returns the credited user and the
/// new balance when points were added. Safe to call twice: the database only
/// credits an invoice once.
pub async fn settle_invoice(
    app: &SharedApp,
    invoice: &CryptoInvoice,
    status: &PaymentStatus,
) -> Option<(i64, i64)> {
    let lang = app.lang_of(invoice.user_id);
    match status.state.as_str() {
        "finished" | "confirmed" | "partially_paid" => {
            let invoiced = invoice.pay_amount.parse::<f64>().unwrap_or(0.0);
            let points = crypto::points_for_payment(
                invoice.price_cents,
                invoiced,
                status.actually_paid,
                points_per_usd(app),
            );
            match points {
                Some(points) => match app.db.credit_crypto_invoice(&invoice.reference, points) {
                    Ok(Some((user_id, balance))) => {
                        log::info!(
                            "Crypto deposit {} credited ({points} Buy Coin)",
                            invoice.reference
                        );
                        let text = fill(
                            &t(lang.as_deref(), "crypto_credited"),
                            &[
                                ("points", points.to_string()),
                                ("balance", balance.to_string()),
                            ],
                        );
                        let _ = app.tg.send_message(&json!(user_id), &text, None).await;
                        Some((user_id, balance))
                    }
                    Ok(None) => None,
                    Err(error) => {
                        log::error!("Crypto credit failed for {}: {error}", invoice.reference);
                        None
                    }
                },
                None => {
                    // A payment that paid nothing yet is not an underpayment.
                    if status.actually_paid <= 0.0 {
                        app.db
                            .set_crypto_invoice_status(&invoice.reference, "confirming");
                        return None;
                    }
                    app.db
                        .set_crypto_invoice_status(&invoice.reference, "underpaid");
                    // The poller keeps checking an underpaid invoice until it
                    // expires, so warn the customer only on the first short
                    // payment instead of every cycle.
                    if invoice.status != "underpaid" {
                        app.db.log_action(
                            0,
                            "crypto_underpaid",
                            &format!("invoice {}", invoice.reference),
                        );
                        let text = fill(
                            &t(lang.as_deref(), "crypto_underpaid"),
                            &[("reference", html_escape(&invoice.reference))],
                        );
                        let _ = app
                            .tg
                            .send_message(&json!(invoice.user_id), &text, None)
                            .await;
                    }
                    None
                }
            }
        }
        "failed" | "refunded" => {
            if app
                .db
                .set_crypto_invoice_status(&invoice.reference, "failed")
            {
                let text = t(lang.as_deref(), "crypto_failed");
                let _ = app
                    .tg
                    .send_message(&json!(invoice.user_id), &text, None)
                    .await;
            }
            None
        }
        "expired" => {
            app.db
                .set_crypto_invoice_status(&invoice.reference, "expired");
            None
        }
        _ => {
            if invoice.status == "waiting" {
                app.db
                    .set_crypto_invoice_status(&invoice.reference, "confirming");
            }
            None
        }
    }
}

/// Background loop body: close expired invoices and settle paid ones. The
/// provider is queried only for invoices that are still open.
pub async fn poll_deposits(app: SharedApp) {
    if !crypto::enabled(&app.settings) {
        return;
    }
    for invoice in app.db.crypto_invoices_for_recheck(50) {
        if is_expired(&invoice.expires_at) {
            app.db
                .set_crypto_invoice_status(&invoice.reference, "expired");
            continue;
        }
        if !crypto::valid_payment_id(&invoice.provider_payment_id) {
            continue;
        }
        match crypto::fetch_payment_status(&app.settings, &invoice.provider_payment_id).await {
            Ok(status) => {
                settle_invoice(&app, &invoice, &status).await;
            }
            Err(error) => log::warn!(
                "Crypto status check failed for {}: {error}",
                invoice.reference
            ),
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}

pub async fn on_callback(ctx: &Ctx, rest: &str) {
    let lang = ctx.app.lang_of(ctx.user_id);
    if !crypto::enabled(&ctx.app.settings) {
        ctx.answer(Some(&t(lang.as_deref(), "crypto_unavailable")), true)
            .await;
        return;
    }
    if let Some(amount) = rest.strip_prefix("pack:") {
        create(ctx, lang.as_deref(), amount).await;
        return;
    }
    if let Some(reference) = rest.strip_prefix("check:") {
        check(ctx, lang.as_deref(), reference).await;
        return;
    }
    open(ctx).await;
}
