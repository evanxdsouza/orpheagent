---
name: hack-club
description: Hack Club know-how for teen hackers. Use for anything about Hack Club, YSWS ("You Ship, We Ship") programs, which programs are open, their rules and deadlines, shipping or submitting a project, Hackatime, Hack Club's free tools (Nest, HCB, subdomains) or the Hack Club Slack.
---

# Hack Club

Read [hackclub.md](hackclub.md) for the rules and tools. It's a cheat sheet, so when a program's own page says something different, the program's page wins.

## Which YSWS programs are open right now

Fetch the live catalog: https://raw.githubusercontent.com/hackclub/YSWS-Catalog/main/api.json

It's a JSON object of sections (`limitedTime`, `indefinite`, `recentlyEnded`, `drafts`), each a list of programs with `name`, `description`, `website`, `status` and `deadline`. To find what's open:

1. Skip the `drafts` and `recentlyEnded` sections: they sometimes still say "active".
2. Keep programs whose `status` is "active", in any case.
3. Drop programs whose deadline has passed. Deadlines are typed by hand (`2026-7-25`, `2026-09`, `Ended October 31st`): a year and month alone means open until that month ends, and keep anything you can't read as a date.

List each as: name (deadline): website, then a one-line description.
