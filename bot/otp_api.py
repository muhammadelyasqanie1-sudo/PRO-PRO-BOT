"""Provider inventory sync.

The Mini App and the admin panel expose a "Provider sync" action that pulls the
provider's number catalogue into the pending-review queue. The module used to be
imported but was missing from the repository, so every sync failed with
``ModuleNotFoundError`` and the Mini App returned a generic 502.

This implementation is deliberately defensive: providers all answer with a
slightly different envelope, so the response is normalised from the shapes that
are commonly used (``data``/``items``/``numbers``/``results`` or a bare list).
Nothing is ever written straight into live stock — numbers land in
``pending_provider_numbers`` and an administrator still has to approve them.
"""
from __future__ import annotations

import asyncio
import json
import os
from typing import Any

import requests

MIN_SYNC_INTERVAL_SECONDS = 30
DEFAULT_BASE = "https://augestel.com/api/v1/iprn"
DEFAULT_PATH = "/messages"
TIMEOUT_SECONDS = 20


class ProviderError(RuntimeError):
    """Raised when the provider call cannot be completed."""


def _endpoint() -> str:
    base = (os.getenv("AUGESTEL_API_BASE") or DEFAULT_BASE).strip().rstrip("/")
    path = (os.getenv("AUGESTEL_MESSAGES_PATH") or DEFAULT_PATH).strip()
    if not path.startswith("/"):
        path = "/" + path
    return base + path


async def _api_keys(db) -> list[str]:
    """Active managed keys first, then the environment key as the fallback."""
    keys = []
    try:
        for row in await db.list_active_api_keys():
            value = str(row.get("api_key") or "").strip()
            if value:
                keys.append(value)
    except Exception:  # a broken key table must not break the sync path
        keys = []
    fallback = (os.getenv("AUGESTEL_API_KEY") or "").strip()
    if fallback and fallback not in keys:
        keys.append(fallback)
    return keys


def _extract_records(payload: Any) -> list[dict[str, str]]:
    """Normalise the provider envelope into [{number, country, range_name}]."""
    if isinstance(payload, dict):
        for key in ("data", "items", "numbers", "results", "records"):
            candidate = payload.get(key)
            if isinstance(candidate, list):
                payload = candidate
                break
            if isinstance(candidate, dict):
                payload = candidate.get("items") or candidate.get("data") or []
                break
        else:
            payload = [payload]

    if not isinstance(payload, list):
        return []

    records: list[dict[str, str]] = []
    for item in payload:
        if isinstance(item, str):
            records.append({"number": item, "country": "", "range_name": ""})
            continue
        if not isinstance(item, dict):
            continue
        number = (
            item.get("number")
            or item.get("phone_number")
            or item.get("phone")
            or item.get("msisdn")
            or item.get("did")
            or ""
        )
        country = (
            item.get("country")
            or item.get("country_name")
            or item.get("countryCode")
            or ""
        )
        range_name = item.get("range") or item.get("range_name") or item.get("name") or ""
        if str(number).strip():
            records.append({
                "number": str(number).strip(),
                "country": str(country).strip(),
                "range_name": str(range_name).strip(),
            })
    return records


def _call_provider(url: str, api_key: str) -> list[dict[str, str]]:
    headers = {
        "Authorization": "Bearer " + api_key,
        "X-API-Key": api_key,
        "Accept": "application/json",
        "User-Agent": "num-bot/1.0",
    }
    try:
        response = requests.get(
            url,
            headers=headers,
            params={"api_key": api_key},
            timeout=TIMEOUT_SECONDS,
        )
    except requests.RequestException as exc:
        raise ProviderError("Could not reach the provider API.") from exc

    if response.status_code == 401 or response.status_code == 403:
        raise ProviderError("The provider rejected every configured API key.")
    if response.status_code == 429:
        raise ProviderError("The provider is rate limiting requests. Wait at least a minute.")
    if response.status_code >= 400:
        raise ProviderError(f"The provider API answered HTTP {response.status_code}.")

    try:
        payload = response.json()
    except (ValueError, json.JSONDecodeError) as exc:
        raise ProviderError("The provider returned a response that is not JSON.") from exc

    if isinstance(payload, dict) and payload.get("success") is False:
        raise ProviderError("The provider reported a failure for this request.")

    return _extract_records(payload)


async def sync_augestel_numbers(db) -> dict[str, int]:
    """Fetch the provider catalogue into the pending review queue.

    Returns ``{"fetched", "added", "duplicates"}``. Raises ``ProviderError`` with
    a message that is safe to show to an administrator.
    """
    if not await _api_keys(db):
        raise ProviderError(
            "No provider API key is configured. Add one under API keys or set AUGESTEL_API_KEY."
        )

    url = _endpoint()
    last = await db.get_setting("last_provider_sync")
    now_ts = await asyncio.to_thread(lambda: int(__import__("time").time()))
    if last.isdigit() and now_ts - int(last) < MIN_SYNC_INTERVAL_SECONDS:
        wait = MIN_SYNC_INTERVAL_SECONDS - (now_ts - int(last))
        raise ProviderError(f"Please wait at least {max(1, wait)} seconds between provider syncs.")

    await db.set_setting("last_provider_sync", str(now_ts))

    records: list[dict[str, str]] = []
    last_error: Exception | None = None
    for api_key in await _api_keys(db):
        try:
            records = await asyncio.to_thread(_call_provider, url, api_key)
            last_error = None
            break
        except ProviderError as exc:
            last_error = exc
            continue

    if last_error is not None:
        raise last_error
    if not records:
        return {"fetched": 0, "added": 0, "duplicates": 0}

    added, duplicates = await db.add_pending_provider_numbers(records)
    return {"fetched": len(records), "added": added, "duplicates": duplicates}
