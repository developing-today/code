# Convex

- **Org:** Convex Inc.
- **Group:** app-platforms
- **What it is:** A reactive backend platform: a document-relational database, TypeScript server functions, file storage and search in one service, where query results stay live and push updates to subscribed clients automatically.
- **Offerings:** Free & Starter at $0 (Starter turns on pay-as-you-go past the free caps); Professional $25 per developer/month; Business and Enterprise from a $2,500/month minimum.
- **Free / trial / eval:** The Free plan includes 1,000,000 function calls/month, 0.5 GB database storage, 1 GB database bandwidth, 20 GB-hours of action compute and 1 GB file storage, for 1–6 developers across up to 40 deployments (figures from Convex's own limits documentation). No credit card is required for the Free plan.
- **Value today:** High — for TypeScript apps, a real low-traffic project runs at $0 with no pause-on-idle behaviour (unlike Supabase's free tier), and the reactive model removes a whole layer of cache/socket plumbing. The trade against Supabase/Neon is a proprietary data model instead of plain Postgres.
- **Watch / caveats:** The Free plan has hard caps; exceeding them needs Starter with billing enabled. Every subscription update counts as a function call, so chatty real-time apps burn the allowance faster than expected, and non-US regions are priced at 1.3x.
- **Sources:** https://docs.convex.dev/production/state/limits ; https://www.budgetforge.dev/tools/convex-pricing-2026 ; https://www.developersdigest.tech/tools/convex
