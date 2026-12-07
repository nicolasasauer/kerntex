# Security

## Supported versions

Fixes go into the next release; only the latest release is supported.

## Reporting a vulnerability

Please don't open a public issue for a security problem. Report it privately:
on GitHub, open the repository's **Security** tab and choose **Report a
vulnerability**
([direct link](https://github.com/nicolasasauer/kerntex/security/advisories/new)).

Helpful in a report: the KernTeX version and platform, what an attacker needs
(for example "the user opens a project from an untrusted ZIP"), and the steps
or a small project that shows it.

You get an answer within a week. Once a fix is released, the advisory is
published and credits you, unless you prefer otherwise.

## What counts

KernTeX opens projects from other people (ZIPs, Git repositories) and shows
PDFs, so these are in scope in particular:

- a project, file name, ZIP or PDF that makes KernTeX read or write outside
  the project folder, or run code, **without** the user compiling it;
- anything that leaks Git sign-ins or sends documents somewhere
  ([PRIVACY.md](PRIVACY.md) says what KernTeX connects to);
- the MCP server for AI assistants ([docs/mcp.md](docs/mcp.md)) reaching
  beyond the open project.

Not a vulnerability in KernTeX: what a document does when it is compiled with
a system TeX installation that allows shell escape (`latexmk` uses your TeX
distribution's settings), and problems in Tectonic, Typst, Git or pdf.js
themselves. Those are best reported to these projects, but tell us too if a
KernTeX release ships an affected version.
