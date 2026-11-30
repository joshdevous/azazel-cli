# azazel documentation

New here? Read [getting started](getting-started.md) first: it installs azazel and sends a first prompt. The pages
below are grouped in the order most people need them.

## Start here

| Page | What it is for |
|---|---|
| [Getting started](getting-started.md) | Install, first run, a first prompt, print mode, updating, uninstalling |
| [The terminal UI](tui.md) | Layout, keys, input prefixes, every slash command, themes |
| [Models and logins](models-and-logins.md) | Providers, roles and fallback chains, thinking levels, API keys, subscription and cloud sign-in |
| [Permissions](permissions.md) | Permission modes, rules, the approval prompt, destructive commands, the git push guard, the kill guard, plan mode |
| [Sessions and checkpoints](sessions-and-checkpoints.md) | Resuming and forking sessions, exporting and sharing, bug reports, compaction, `/rewind` |
| [Migrating from another harness](migrating.md) | `azazel migrate` and `/migrate`: models, keys, skills, commands, MCP servers, settings, conversations and memory from pi, omp, jcode, Claude Code and Codex CLI |

## Configure

| Page | What it is for |
|---|---|
| [Configuration](configuration.md) | Config files, load order, every setting, trace export, trust, command-line flags, subcommands |

## Work as a team

| Page | What it is for |
|---|---|
| [The team](team.md) | Built-in agents, writing your own, parallel tasks, messaging and stopping agents, worktrees |
| [Goals](goals.md) | `/goal` and `azazel goal`, the checker, verify commands, the verifier agent |

## Give agents more to work with

| Page | What it is for |
|---|---|
| [Tools](tools.md) | Every tool an agent can call |
| [Memory](memory.md) | Project memory, recall, the code index, document collections |
| [Web and browser](web-and-browser.md) | Web search backends, web fetch, driving Chromium |
| [GitHub](github.md) | `issue://` and `pr://`, `#12` in prompts, `/issues`, `/prs`, `/pr`, `/review` |
| [Screen and playtesting](screen-and-playtesting.md) | Screen capture and input, the playtester agent |
| [Media and sprites](media-and-sprites.md) | Image, video, 3D and audio generation; sprite sheets for game engines |
| [Language servers](lsp.md) | Diagnostics after edits, definitions, references, renames |
| [Voice](voice.md) | Dictating prompts, spoken replies, speech services and recorder programs |

## Work away from the terminal

| Page | What it is for |
|---|---|
| [Background sessions, schedules and remote work](background-and-remote.md) | `azazel bg`, `ps`, `logs`, `attach`, `kill`; `azazel schedule` and triggers; working on another machine with `--ssh` |
| [Remote](remote.md) | Following and steering a session from a browser or a phone: pairing links, access levels, the HTTP and WebSocket API |
| [Hosted](hosted.md) | `azazel serve`: running azazel as a server behind a user name and password, the account, TLS and reverse proxies |

## Extend azazel

| Page | What it is for |
|---|---|
| [MCP](mcp.md) | Connecting MCP servers; serving azazel to another MCP client |
| [Hooks](hooks.md) | Running commands on tool calls and other events |
| [Rules](rules.md) | Rule files that apply always, by path or on request; stream rules; other tools' rule files |
| [Extensions](extensions.md) | Luau scripts and Rust extensions |
| [Skills and commands](skills-and-commands.md) | Skills, built-in skills, custom slash commands |
| [Packages](packages.md) | Installing bundles of skills, agents, commands and extensions |
| [RPC mode](rpc.md) | Driving azazel from another program over JSON lines; the protocol and client crates |
| [Agent Client Protocol](acp.md) | Using azazel as the agent of an editor that speaks ACP |
