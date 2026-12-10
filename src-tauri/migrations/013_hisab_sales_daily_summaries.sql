-- Hisab Desktop Migration 013: Precomputed Date-Keyed Sales Daily Summaries
-- Stores exact 64-bit integer paise Net Sales totals (active + archived historical)
-- keyed by IST calendar date (YYYY-MM-DD), using primary key B-tree range queries.

CREATE TABLE IF NOT EXISTS sales_daily_summaries (
    summary_date TEXT PRIMARY KEY,
    gross_sales_paise INTEGER NOT NULL DEFAULT 0,
    sales_returns_paise INTEGER NOT NULL DEFAULT 0,
    net_sales_paise INTEGER NOT NULL DEFAULT 0,
    sales_count INTEGER NOT NULL DEFAULT 0,
    returns_count INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);
