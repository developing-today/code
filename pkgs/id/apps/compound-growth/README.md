# Compound Growth

Project a balance growing at a yearly rate, with an optional contribution at the end of each year. $10,000 at 7% for 10 years grows to $19,671.51; the panel also shows how much was put in, the growth, a year-by-year table, and the doubling time next to the Rule of 72 (at 8%, about 9.01 years against 72 / 8 = 9.00).

Enter `grow 10000 7 10` on the line-based host, or `grow 1000 10 3 100` to add $100 at the end of each year. The `example`, `help` and `reset` commands work across hosts.

Enter a starting balance and a yearly contribution from $0 to $999999.99 (at least one above $0), a yearly rate from 0 to 100 percent with up to two decimals, and 1 to 50 whole years. Interest compounds once a year. Balances are exact: the app keeps the whole fraction in integers and rounds each year-end balance to the cent once, so no rounding builds up from year to year. Doubling time comes from a fixed-point logarithm. Unlike Savings Goal, it never solves for a deposit. It makes no transfers or network requests.
