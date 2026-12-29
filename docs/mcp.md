# Finora Local MCP Server Guide

Finora exposes an opt-in, loopback-only **Model Context Protocol (JSON-RPC 2.0)** server on `http://127.0.0.1:17422/mcp` so external AI tools (Claude Desktop, Cursor, Windsurf, or custom scripts) can analyze finances, help categorize transactions, and import external assets safely.

## Quick Setup

1. Open **Finora → Settings → MCP** on your host Mac.
2. Click **Turn on MCP server**.
3. Copy the one-time **Bearer token** (`fnm_...`). Finora persists only its SHA-256 hash in `mcp.json` (`0600`).
4. Add the server config to your AI client:

```json
{
  "mcpServers": {
    "finora": {
      "url": "http://127.0.0.1:17422/mcp",
      "headers": {
        "Authorization": "Bearer fnm_your_token_here"
      }
    }
  }
}
```

## Automatic AI Discovery

Connected AI clients learn how to use Finora automatically in three ways:

1. **`initialize.instructions`** — Sent on every MCP handshake with Finora's core workflow and safety rules.
2. **`tools/list`** — Dynamically advertises only the tools enabled under your current permission toggles, with full JSON Schemas.
3. **`get_usage_guide`** — A read-only tool that returns a structured playbook tailored to your currently active permissions (`allow_raw_transactions`, `allow_write`, `allow_external_assets`).

An HTTP `GET http://127.0.0.1:17422/mcp` (with Bearer auth) also returns server metadata and `"guide_tool": "get_usage_guide"`.

## Permission Tiers & Tools (17 total)

| Tier | Toggle in Settings → MCP | Tools |
| --- | --- | --- |
| **Summary & Guide** | Always on when MCP is enabled | `get_usage_guide`, `get_financial_summary`, `get_budget_status`, `get_savings_goals`, `get_wealth_overview`, `get_monthly_trends`, `list_categories`, `list_accounts`, `list_external_assets` |
| **Raw Transactions** | `Allow reading individual transactions` (default OFF) | `list_transactions`, `list_uncategorized_transactions` |
| **Write & Rules** | `Allow categorizing transactions & creating rules` (default OFF) | `categorize_transaction`, `categorize_transactions_batch`, `create_category_rule`, `update_transaction_flags` |
| **External Assets** | `Allow importing external assets` (default OFF) | `import_external_assets`, `clear_external_assets` |

## Recommended Workflows

### 1. Analyze Spending & Wealth
1. Call `get_financial_summary` (optional `month: "YYYY-MM"`).
2. Call `get_budget_status`, `get_monthly_trends`, `get_savings_goals`, or `get_wealth_overview` as needed.

### 2. Categorize Uncategorized Transactions
1. Call `list_categories` to fetch valid active `category_id` values.
2. Call `list_uncategorized_transactions` (up to 100 per call).
3. Ask the user to confirm ambiguous items (peer-to-peer transfers, BNPL, reimbursements, shared expenses).
4. Use `create_category_rule` (`exact`, `contains`, or `regex`; `apply_existing: true` only updates currently uncategorized rows) for recurring merchants.
5. Use `categorize_transactions_batch` (max 100) and `update_transaction_flags` (`is_recurring`, `is_transfer`, `category_id`, `note`).

### 3. Import External Assets (Isolated Table)
External cash, holdings, and liabilities are stored in a dedicated **`external_assets`** table tagged `source = 'external'`, separate from native bank and broker tables.

1. **Avoid duplicates:** Call `list_accounts` first (safe metadata only — names, providers, currencies, counts, never IBANs or credentials).
2. **Preview first:** Call `import_external_assets` with `dry_run: true`, a clear `source_label` (e.g. `"IBKR"`, `"ColdWallet"`), stable `external_key` per item, ISO 3-letter `currency`, and `as_of_date` (`YYYY-MM-DD`).
3. **Apply:** Confirm the `created_count` / `updated_count` preview with the user, then re-run with `dry_run: false`. Re-importing with the same `(source_label, external_key)` updates in place without duplicating.
4. **Clear anytime:** Use `clear_external_assets` (with `dry_run: true` first, optional `source_label`) or click **Clear all** in **Settings → MCP**. Native bank, eToro, and transaction tables are never touched.

## Copy-Paste Prompt Templates

### General Review
> Connect to my Finora MCP server, call `get_usage_guide`, then summarize my cashflow, budget status, recurring floor, and savings goal progress for this month.

### Safe External Asset Sync
> Connect to Finora MCP and call `get_usage_guide` and `list_accounts` first so we do not duplicate any bank or broker accounts already in Finora. Preview importing my external holdings via `import_external_assets` with `dry_run: true` and today's `as_of_date`, show me the diff, and wait for my confirmation before writing.

### Categorize Uncategorized Transactions
> Connect to Finora MCP, call `list_categories` and `list_uncategorized_transactions`, propose categories for clear merchants, and ask me before updating ambiguous transfers or reimbursements. Use `create_category_rule` where appropriate and mark confirmed subscriptions with `is_recurring: true`.

## Security Guarantees

- **Loopback only:** Strictly binds `127.0.0.1:<port>` (never `0.0.0.0` or LAN). Admin routes return `403 Forbidden` over LAN sync.
- **No secrets exposed:** Passwords, API keys, backup keys, session IDs, external account UIDs, and IBANs are never returned by any MCP tool.
- **One-time Bearer token:** Rotate or disable the server anytime in **Settings → MCP**.
