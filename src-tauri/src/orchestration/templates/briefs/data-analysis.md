Analyse our 2026 sales and write a short report for the owners' meeting on 15 January 2027.

The data: data/raw/sales_2026.csv, one row per order line: order_id, date, customer_id, country, product, category, quantity, unit_price (EUR), discount (0–1), channel (web, shop or wholesale). About 80,000 rows. Leave data/raw/ exactly as it is.

The questions:
1. How did revenue (quantity × unit_price × (1 − discount)) develop month by month, and against 2025 if data/raw/sales_2025.csv is there?
2. Which ten products and which categories brought the most revenue, and the most margin if data/raw/costs.csv gives unit costs?
3. How much did each channel bring, and how did its share change through the year?
4. Which countries grew and which shrank, and by how much?
5. How many customers bought again within 90 days of their first order, per quarter?

Cleaning comes first, in one script that runs again from the raw file: parse the dates, drop exact duplicate lines, keep returns (negative quantities) but count them apart, and list every row dropped and why.

Use Python with pandas and matplotlib, or what this folder already uses. One chart per question as PNG in outputs/, labelled and readable in black and white.

The report (reports/sales-2026.md): five bullet points that sum it up, then a section per question with its chart, the numbers behind it and what they cannot tell us. At most four pages. The checker recomputes every number in the report before you accept it.

Ask me to approve the plan (the questions as you will answer them, and the cleaning rules) first.
