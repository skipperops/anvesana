# Anvesana

An interactive, browser-based Linux CLI learning and practice platform for DevOps, SRE, Linux administration, and software development.

Anvesana provides a hands-on environment for exploring Linux command-line utilities, text processing, log analysis, system inspection, and troubleshooting workflows directly in the browser.

## Project Status

Planning and architecture validation.

No application implementation has started.

## Technology Direction

- Rust
- WebAssembly (WASM)
- Browser-side execution
- Isolated Virtual Filesystem (VFS)

## Project Principles

- **Anonymous access** — No account or registration required.
- **Zero monthly infrastructure budget** — Designed to operate without recurring backend infrastructure costs.
- **Beginner to Advanced** — Learning content ranging from fundamental Linux commands to advanced operational workflows.
- **Shared execution engine** — Guided Challenges and Full Terminal use the same underlying execution engine.
- **Flexible validation** — Accept valid alternative solutions rather than enforcing a single command or approach.
- **Browser-native execution** — Execute commands locally in the browser without requiring a remote Linux server.

## Learning Scope

- **Linux CLI Fundamentals** — Essential shell commands and command-line workflows.
- **Text Processing** — `grep`, `sed`, `awk`, `cut`, `sort`, `uniq`, and related utilities.
- **Log Analysis** — Searching, filtering, parsing, and analyzing application and system logs.
- **File & Data Inspection** — Working with files, structured text, and command output.
- **System Administration** — Exploring processes, disk usage, permissions, and system information.
- **Networking Utilities** — Practicing common command-line networking tools.
- **Pipelines & Shell Workflows** — Combining commands using pipes, redirection, and other Unix conventions.
- **DevOps & SRE Workflows** — Practical exercises inspired by real-world operational tasks and troubleshooting scenarios.

## Core Learning Experience

- **Guided Challenges** — Step-by-step exercises with objectives, sample data, and flexible solution validation.
- **Full Terminal** — An interactive command-line environment for independent experimentation.
- **Shared Execution Environment** — Both learning modes operate on the same execution engine and compatible virtual filesystem.
- **Progressive Difficulty** — Structured learning paths from beginner to advanced levels.

## Architecture Principles

- Rust-based execution engine compiled to WebAssembly.
- Browser-side command execution.
- Isolated virtual filesystem for file operations and challenge environments.
- No dependency on remote shell execution.
- Reusable command execution and validation architecture.
- Designed for extensibility as additional Linux utilities and learning modules are introduced.

## Documentation

Architecture decisions, technical specifications, implementation plans, and development notes will be maintained in the `docs/` directory.

Documentation will serve as the primary reference for project architecture and implementation decisions.
