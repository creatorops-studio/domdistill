# Security policy

## Reporting a vulnerability

Do not open a public issue. Email the maintainer via the contact listed on
https://creatorops-studio.pages.dev and describe the issue, the affected
version, and steps to reproduce. We will acknowledge within 5 business days.

## Scope notes

- This tool reads HTML files you point it at (or stdin) and writes JSON /
  Markdown you point it at. It never uploads anything anywhere: the free
  build makes zero network calls — it has no network code at all.
- It never fetches pages, never runs JavaScript, never bypasses anti-bot
  systems, never solves CAPTCHAs, and never rotates proxies. There is no
  code path in this tool that could do any of those things.
- It never executes JavaScript or any other embedded code in the HTML it
  distills. Script and style contents are pruned, never executed.
- HTML input is untrusted data: it is parsed with a real HTML parser
  (scraper/html5ever) with a depth cap, and output is JSON-escaped /
  Markdown-escaped where applicable. If you find an input that crashes
  the tool or escapes the output format, that is a bug — report it.
