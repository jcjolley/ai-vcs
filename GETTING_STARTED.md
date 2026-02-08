# AI-VCS Getting Started Guide (for AI Agents)

**Purpose:** Walk an AI agent through every common version control scenario, comparing AI-VCS to git, and highlighting where the paradigm differs. Covers both the local MVP (SQLite) and the collaborative tier (PostgreSQL + pgvector).

---

## Core Principles (How to Think About AI-VCS)

### 1. Entities, Not Files

In git, the atom is a **file**. You create files, edit files, diff files, commit files.

In AI-VCS, the atom is a **semantic entity** — a function, class, type, test, or module. Files are just a rendering format for external tools (compilers, test runners, linters). You never edit a file directly. You edit entities in a graph, and files are derived when needed.

**Mental model shift:** Instead of "I'm going to edit `src/auth/login.ts`," think "I'm going to update the `auth.login` entity."

### 2. Graph Is the Only Write Authority

All writes go through the graph. Files are read-only derived views. If someone edits a file on disk, the graph doesn't know about it until explicitly told (`aivcs ingest`). This is the opposite of git, where the filesystem IS the working copy.

### 3. Every Change Has a Paper Trail

Git lets you commit with `git commit -m "stuff"` and no further ceremony. AI-VCS has two levels:

- **Exploration chains** (lightweight): Every `aivcs_patch` and `aivcs_entity` mutation is automatically tracked in an exploration chain. No ADR or tests required. This is your working copy — you can see what's dirty, diff against last commit, and roll back.

- **Transaction chains** (full ceremony): When you're ready to commit, you promote the exploration chain (or create a fresh transaction chain) with an ADR, acceptance criteria, tests, and test_proves. The system validates end-to-end.

This two-tier approach gives agents the freedom to iterate quickly while ensuring committed changes are well-documented and tested.

### 4. Render Rarely, Materialize Lazily

Files don't exist on disk most of the time. The graph holds everything. Files are only written to disk ("materialized") when an external tool needs them:
- Running tests
- Building/compiling
- Committing (needs tests to run)
- Explicit request (`aivcs render --materialize`)

Between those moments, everything lives in the graph + snapshots.

### 5. Relationships Are First-Class

Git knows nothing about relationships between code elements. AI-VCS tracks 17 relationship types across four categories:

- **Structural:** Contains, Imports, Exports, Extends, Implements
- **Behavioral:** Calls, TestedBy, Documents
- **Data flow:** Consumes, Produces, Throws, Defines
- **Type:** GenericOf, TypeParam, UnionOf, IntersectionOf, FieldOf

This enables impact analysis that git can't do — you can trace how a signature change propagates through callers, implementors, and consumers.

### 6. Two Tiers: Local and Collaborative

- **Local tier (SQLite):** Single agent, single machine. No branching, no remote. Chains handle concurrency within the single graph.
- **Collaborative tier (PostgreSQL + pgvector):** Multi-agent, networked. Branching, semantic merge, merge requests, real-time coordination. The database is the remote — no push/pull needed.

---

## Scenario Walkthroughs

### Scenario 1: Initialize a New Project

**Git:**
```bash
git init
```

**AI-VCS:**
```bash
aivcs init --name my-project
# Creates .aivcs/ directory with:
#   aivcs.db — SQLite database (runs schema migrations automatically)
```

**Difference:** AI-VCS creates a database rather than a `.git` directory. Language detection is automatic based on file extension during ingest.

---

### Scenario 2: Import an Existing Codebase

**Git:**
```bash
git add .
git commit -m "Initial import"
```

**AI-VCS:**
```bash
# Recursive import — discovers files via git ls-files (or directory walk)
aivcs ingest --recursive

# Or single file:
aivcs ingest src/auth/login.ts
```

Each file is processed based on its extension:
- **Code files** (`.ts`, `.tsx`, `.rs`) are parsed with tree-sitter to extract entities
- **Non-code files** (Terraform, YAML, Dockerfiles, etc.) are tracked as File entities with full content

For code files, the parser extracts:

- **Module entities** — one per file (e.g., `auth.login` module for `src/auth/login.ts`)
- **Code entities** — functions, classes, types, tests, interfaces, and their methods
- **Contains relationships** — module→entity, class→method (structural hierarchy)
- **Exports relationships** — module→exported entity (with `is_default` metadata)
- **Imports relationships** — importing module→imported entity (cross-file, with source path metadata)
- **Implements relationships** — class→interface, struct→trait (when target exists in graph)
- **Extends relationships** — class→parent class, trait→supertrait (when target exists in graph)
- **DataFlow relationships** — Consumes, Produces, Throws, Defines (from type signatures)

For non-code files, ingest creates a single **File entity** with the full content stored as source. No sub-entities are extracted.

After import, you can query "what types does `auth.login` consume?" — git can't answer that.

**Notes:**
- The `intent` field is NOT populated by ingest — it requires agent enrichment (see "Entity Intent" below)
- Implements/Extends are only created when the target entity exists in the graph (external interfaces are skipped silently)
- Use `--force` to re-ingest files that haven't changed since last ingest
- Binary files, lock files, and common generated directories (node_modules, target, .git) are automatically excluded

---

### Scenario 3: Create New Code (Add a Feature)

**Git:**
```bash
vim src/auth/login.ts
git add src/auth/login.ts
git commit -m "Add login function"
```

**AI-VCS (lightweight scaffolding):**
```
# Create entity stub — immediately available in the graph
aivcs_entity({
  action: "create",
  name: "auth.login",
  kind: "function",
  source: "export function login(user: string, pass: string): string { ... }",
  intent: "Authenticate users against the credential store and issue session tokens"
})
# → Entity created in DEFINED state
# → Intent stored (optional but recommended — explains WHY this entity exists)

# Iterate on the source via patches (tracked in an exploration chain)
aivcs_patch({
  entityName: "auth.login",
  source: "export function login(user: string, pass: string): string { /* v2 */ }"
})
# → Exploration chain auto-created: "patch: auth.login"
```

**AI-VCS (full commit):**
```
aivcs_commit({
  entityName: "auth.login",
  type: "feature",
  context: "Users need to authenticate",
  author: "josh",
  acceptance_criteria: [
    "login accepts username and password parameters",
    "login returns a session token on success",
    "login throws AuthError on invalid credentials"
  ],
  testProves: [
    "login accepts username and",
    "login returns a session token",
    "login throws AuthError on invalid"
  ],
  implementationSource: "export function login(user: string, pass: string): string { ... }"
})
# → Creates entity, ADR, chain, snapshots in one atomic operation
# → Chain committed with author attribution
```

**Difference:** Two paths depending on certainty. Entity create + patch for iterating, full commit for production-ready work. Both are tracked.

---

### Scenario 4: Edit Existing Code

**Git:**
```bash
vim src/auth/login.ts
git add src/auth/login.ts
git commit -m "Fix login error handling"
```

**AI-VCS (iterative patching):**
```
# Patch 1 — tracked in exploration chain automatically
aivcs_patch({
  entity: "auth.login",
  source: "export function login(user: string, pass: string): string { /* attempt 1 */ }"
})
# → Exploration chain created (or appended to existing one for this entity)
# → Pre-patch state saved for rollback
# → File snapshot invalidated

# Patch 2 — same chain, refining
aivcs_patch({
  entity: "auth.login",
  source: "export function login(user: string, pass: string): string { /* attempt 2 */ }"
})

# Happy with it? Commit:
aivcs_commit({
  entityName: "auth.login",
  type: "bugfix",
  root_cause: "Login didn't handle empty password",
  acceptance_criteria: ["login throws AuthError when password is empty"],
  testProves: ["login throws AuthError when password"],
  implementationSource: "export function login(user: string, pass: string): string { /* final */ }"
})

# Not happy? Discard all patches:
aivcs_abandon({ chain_id: "tx_exploration_abc" })
# → Entity restored to pre-chain state
```

**Difference:** Every patch is tracked. You can see what's dirty, diff against the baseline, and either commit or roll back. Git's staging area equivalent is the exploration chain.

---

### Scenario 5: View Current Status

**Git:**
```bash
git status
# Shows: modified files, staged files, untracked files
```

**AI-VCS:**
```
aivcs_status()
# Returns:
#   version: 42
#   entities: { total: 87, implemented: 75, defined: 12 }
#   chains: { total: 5, in_flight: 2 }
#   embeddings: 87
```

For more detail, use the CLI:
```bash
aivcs status
# Shows entity counts by state (DEFINED, IMPLEMENTED, etc.)
# Shows chain summary

aivcs drift
# Detects files on disk that have drifted from graph snapshots
# Returns: drifted file paths + hash mismatches
```

**Difference:** Git status is file-centric ("what files changed?"). AI-VCS status shows:
- **Entity health** (how many defined vs implemented?)
- **Chain activity** (how many in-flight chains?)
- **Drift detection** (via separate `aivcs drift` command)

---

### Scenario 6: View Diff (What Specifically Changed?)

**Git:**
```bash
git diff                    # Unstaged changes
git diff --staged           # Staged changes
git diff HEAD~1             # Compared to last commit
git diff branch1..branch2   # Between branches
```

**AI-VCS (retrospective — what snapshots exist):**
```
aivcs_history({
  entityName: "auth.login",
  limit: 10
})
# Returns snapshots — each is a point-in-time capture of the entity:
#   snapshots: [
#     { id: "snap_...", chain_id: "tx_abc", state: "IMPLEMENTED", snapshot_at: ..., has_source: true },
#     { id: "snap_...", chain_id: "tx_def", state: "DEFINED", snapshot_at: ..., has_source: false }
#   ]
```

To compare snapshots, retrieve the full source from each via `aivcs_get` and diff them yourself.

**AI-VCS (forward-looking — what would break?):**
```
aivcs_whatIf({
  entity: "auth.login",
  proposedSource: "..."
})
# Returns: contract changes, affected entities, breaking changes, risk score
```

**Difference:** Git diff is line-by-line text comparison. AI-VCS has:
- `aivcs_history` — shows entity snapshots over time (state changes, chain associations)
- `aivcs_whatIf` — semantic forward-looking impact analysis (no git equivalent)

---

### Scenario 7: View History / Log

**Git:**
```bash
git log                          # Project history
git log -- src/auth/login.ts     # File history
git blame src/auth/login.ts      # Line-by-line attribution
```

**AI-VCS (entity history):**
```
aivcs_history({
  entityName: "auth.login",
  limit: 10
})
# Returns snapshots — point-in-time captures linked to chains:
#   entity: "auth.login"
#   snapshots: [
#     { id: "snap_...", chain_id: "tx_abc", state: "IMPLEMENTED", snapshot_at: ..., has_source: true },
#     { id: "snap_...", chain_id: "tx_def", state: "DEFINED", snapshot_at: ..., has_source: false }
#   ]
```

**AI-VCS (project-wide log via CLI):**
```bash
aivcs history
# Returns recent chains with their commit status:
#   Chains:
#     tx_abc  "feature: auth.login"     COMMITTED  2024-01-15
#     tx_def  "bugfix: auth.validate"   COMMITTED  2024-01-14
```

**Difference:** Git history records *what* changed (diffs). AI-VCS records *why* (ADRs linked to chains) and *what* (entity snapshots). Every change traces back to a documented decision.

---

### Scenario 8: Branching (Work on Multiple Things in Parallel) *(Collaborative Tier — Planned)*

**Git:**
```bash
git checkout -b feature/oauth
# ... work on OAuth ...
git checkout main
git checkout -b feature/rate-limiting
# ... work on rate limiting ...
```

**AI-VCS (local tier — SQLite):**

No branching on SQLite. Multiple chains can be active simultaneously on non-overlapping entities. If two chains touch the same entity, one gets BLOCKED. For parallel alternatives of the same entity, use `version_ns` ("auth.login" v1 and v2 as separate entities).

**AI-VCS (collaborative tier — PostgreSQL):**
```
# Create a branch — copy-on-write, stores only overrides
aivcs_branch({ action: "create", name: "feature/oauth", from: "main" })

# Switch to it
aivcs_branch({ action: "switch", name: "feature/oauth" })

# Work on the branch — patches, entity creates, all scoped to this branch
aivcs_patch({ entity: "auth.login", source: "... add provider param ..." })
aivcs_entity({ action: "create", name: "auth.oauth", kind: "function", source: "..." })

# Commit on the branch
aivcs_commit({ entityName: "auth.oauth", ... })

# Switch back
aivcs_branch({ action: "switch", name: "main" })
# auth.login is unchanged on main — branch changes are isolated
```

**Difference:** Git branches fork files. AI-VCS branches fork entities. A branch with 3 entity changes out of 50,000 stores 3 rows, not 50,000. And merge is semantic — see Scenario 9.

---

### Scenario 9: Merging *(Collaborative Tier — Planned)*

**Git:**
```bash
git checkout main
git merge feature/oauth
# CONFLICT in src/auth/login.ts — line-by-line text conflict
# Manually resolve conflict markers: <<<< ==== >>>>
git add src/auth/login.ts
git commit
```

**AI-VCS (local tier — chain conflict resolution):**
```
# Chain is BLOCKED — another chain committed changes to the same entity
# 1. Inspect what changed
aivcs_get({ name: "auth.login", include: ["source"] })
aivcs_history({ entityName: "auth.login" })

# 2. Abandon the blocked chain
aivcs_abandon({ chain_id: "tx_blocked" })

# 3. Re-patch with updated implementation against the new baseline
aivcs_patch({ entityName: "auth.login", source: "... updated ..." })

# 4. Commit
aivcs_commit({ entityName: "auth.login", ... })
```

**AI-VCS (collaborative tier — semantic branch merge):**
```
aivcs_merge({ from: "feature/oauth", into: "main", strategy: "auto" })
# Returns:
#   merged: true
#   entities: {
#     clean: ["auth.oauth", "auth.oauthCallback"],     — no conflict
#     autoMerged: ["auth.login"],                        — different aspects, auto-resolved
#     conflicted: []                                      — would need manual resolution
#   }
#   autoMergeDetails: [{
#     entity: "auth.login",
#     reason: "Branch modified signature (added provider param),
#              main modified body (fixed error handling).
#              Changes are to different aspects — auto-merged.",
#     confidence: "high"
#   }]
```

**Difference:** This is where entity-first VCS shines. Git sees text lines and produces conflict markers. AI-VCS understands entity contracts — it knows that a signature change and a body change are independent aspects. It can auto-merge changes that git would flag as conflicts. When there IS a real conflict, it's described semantically ("both branches changed the return type") not textually ("line 7 conflicts").

---

### Scenario 10: Revert / Undo Changes

**Git:**
```bash
git revert HEAD              # New commit undoing the last one
git reset --hard HEAD~1      # Destroy last commit (dangerous)
git checkout -- file.ts      # Discard uncommitted changes
```

**AI-VCS (discard uncommitted patches):**
```
# Abandon the exploration chain — restores all entities to pre-chain state
aivcs_abandon({ chain_id: "tx_exploration_abc" })
# → All patched entities restored to their state before the chain started
# Equivalent to: git checkout -- .
```

**AI-VCS (revert a committed change):**
```
# Reverts go through the full commit pipeline with an ADR explaining why
aivcs_commit({
  entityName: "auth.login",
  type: "refactor",
  context: "Reverting OAuth changes — introduced regression in session handling",
  acceptance_criteria: ["auth.login restores pre-OAuth behavior"],
  implementationSource: "<source from historical entity_snapshot>",
  testSource: "...",
  testProves: ["auth.login restores pre-OAuth"]
})
```

**Difference:** Uncommitted revert is instant (abandon the whole chain). Committed revert is intentionally a full pipeline operation — the revert itself becomes a documented decision with an ADR explaining why.

---

### Scenario 11: Search the Codebase

**Git:**
```bash
git grep "login"                    # Text search
git log -S "login" --all            # Find commits that added/removed "login"
```

**AI-VCS:**
```
aivcs_search({
  query: "authentication login",
  limit: 10
})
# Currently: substring matching on entity names
# Returns entities whose names contain the query terms
# Future: semantic search via embeddings (infrastructure exists, needs real embedding backend)
```

**Difference:** Git search is file-level text grep. AI-VCS search operates on the entity graph — you search for entities by name, kind, or (eventually) semantic similarity. Even with substring matching, searching entities is more precise than searching files because entities have names, kinds, and relationships.

---

### Scenario 12: Refactor / Rename

**Git:**
```bash
git mv src/auth/login.ts src/auth/authenticate.ts
git commit -m "Rename login to authenticate"
```

**AI-VCS:**
```
aivcs_entity({
  action: "rename",
  entity: "auth.login",
  name: "auth.authenticate"
})
# Side effects:
#   1. Old name recorded in entity_previous_names with timestamp
#   2. File snapshots for old AND new inferred paths invalidated
#   3. Tracked in exploration chain
#   4. Agent should run aivcs_whatIf to discover affected callers

# Then patch callers as needed:
aivcs_patch({ entity: "routes.authHandler", source: "... updated import ..." })
```

**Difference:** Git tracks renames heuristically (by content similarity). AI-VCS tracks them explicitly with full history. The relationship graph tells you exactly which callers need updating.

---

### Scenario 13: Delete Code

**Git:**
```bash
git rm src/auth/legacy.ts
git commit -m "Remove legacy auth"
```

**AI-VCS (deprecate — preferred):**
```
aivcs_entity({ action: "deprecate", entity: "auth.legacyLogin" })
# → State transitions to DEPRECATED
# → Entity snapshot created (preserves history)
# → Entity and all history preserved
# → Tracked in exploration chain
```

**AI-VCS (hard delete — cleanup only):**
```
aivcs_entity({ action: "delete", entity: "auth.legacyLogin", force: true })
# → Entity, relationships, ADRs, snapshots, embeddings all deleted
# → Use only for erroneously created entities
```

**Difference:** AI-VCS prefers deprecation over deletion. A deprecated entity stays in the graph with full history — you can always see what was there and why it was removed. Hard delete is the nuclear option for cleanup.

---

### Scenario 14: Add Tests

**Git:** Git doesn't know about tests. You write test files and commit them like any other code.

**AI-VCS:**
```
aivcs_commit({
  entityName: "auth.login",
  type: "test",
  acceptance_criteria: ["login is tested for empty password case"],
  testProves: ["login is tested for empty password"],
  implementationSource: "describe('login', () => { it('rejects empty password', ...) })"
})
```

**Difference:** Tests are semantically linked to entities via `test_proves` records and ADRs. You can query which acceptance criteria are proven — git can't answer that.

---

### Scenario 15: Impact Analysis (No Git Equivalent)

**Git:** Doesn't exist. You grep, you guess, you miss things.

**AI-VCS:**
```
aivcs_whatIf({
  entity: "auth.login",
  proposedSource: "export function login(user: string, pass: string, mfa?: string): string { ... }",
  depth: 5
})
# Returns:
#   contractChanges: [{ type: "consumes_added", breaking: false, details: "New optional param: mfa" }]
#   affectedEntities: [
#     { name: "routes.authHandler", depth: 1, reason: "calls auth.login", autoFixable: true },
#     { name: "middleware.requireAuth", depth: 2, reason: "calls routes.authHandler" }
#   ]
#   metrics: { affectedCount: 2, breakingCount: 0, riskScore: 0.15, risk: "low" }
```

**Difference:** The killer feature. AI-VCS knows the full dependency graph, so it tells you exactly what breaks, at what depth, and whether it's auto-fixable. Git has no concept of this.

---

### Scenario 16: Work With External Tools (Tests, Build, Lint)

**Git:** Files are always on disk. External tools just work.

**AI-VCS:**
```
# Materialize a specific file so the compiler can see it
aivcs_render({ file_path: "src/auth/login.ts", materialize: true })

# Materialize all files via CLI
aivcs render --all
```

After materializing, run your existing test runner and build tools directly (vitest, cargo test, tsc, etc.).

**Difference:** Since files don't normally exist on disk, you must materialize them before external tools can see them. The entity graph is the source of truth; files are derived views.

**Usability note:** `ls src/` might show nothing until you materialize. The code exists in the graph, not on disk.

---

### Scenario 17: Collaboration (Multiple Agents) *(Collaborative Tier — Planned)*

**Git:**
```bash
git push origin feature/oauth
git pull origin main
# Each person has a full local copy
```

**AI-VCS (local tier):** Single agent, single machine. No remote.

**AI-VCS (collaborative tier):**
```toml
# config.toml
[storage]
backend = "postgresql"
connection = "postgresql://aivcs:pass@host:5432/myproject"
```

The database IS the remote. Multiple agents connect simultaneously. No push/pull needed — everyone reads and writes the shared graph.

```
# Agent A (working on OAuth)
aivcs_branch({ action: "create", name: "feature/oauth" })
aivcs_patch({ entity: "auth.login", source: "..." })

# Agent B (working on rate limiting) — different branch, no interference
aivcs_branch({ action: "create", name: "feature/rate-limiting" })
aivcs_entity({ action: "create", name: "api.rateLimiter", ... })

# Real-time awareness via LISTEN/NOTIFY:
# When Agent A commits on main, Agent B gets notified if it affects their entities
```

**Difference:** Git distributes full copies and syncs via push/pull. AI-VCS shares a single graph — agents see each other's work in real time, entity-level advisory locks prevent concurrent patches to the same entity on the same branch, and LISTEN/NOTIFY provides event awareness.

---

### Scenario 18: Merge Requests (Code Review) *(Collaborative Tier — Planned)*

**Git:**
```bash
git push origin feature/oauth
# Open PR on GitHub — reviewer sees file diffs, comments on lines
```

**AI-VCS (collaborative tier):**
```
# Open a merge request
aivcs_mr({
  action: "create",
  source: "feature/oauth",
  target: "main",
  title: "Add OAuth support",
  description: "Adds OAuth 2.0 flow with Google and GitHub providers"
})
```

**What the MR contains** (auto-generated):
```
Entity Changeset:
  + auth.oauth          (function)  — "Handle OAuth 2.0 authorization flow"
  + auth.oauthCallback  (function)  — "Process OAuth provider callback"
  + auth.OAuthConfig    (type)      — "Configuration for OAuth providers"
  ~ auth.login          (function)  — added optional `provider` parameter

Per-Entity Detail (auth.login):
  Signature: login(user, pass) → login(user, pass, provider?)
  Return type: string → AuthResult (BREAKING)
  ADR: "Support OAuth providers alongside password auth"
  Test coverage: 3/3 acceptance criteria proven

Impact Analysis:
  Breaking changes: 1 (return type of auth.login)
  Affected callers: 4
  Auto-fixable: 3
  Requires manual fix: 1 (middleware.requireAuth)
  Risk score: 0.45 (medium)

Checks:
  ✅ AC Coverage        All 5 criteria proven
  ✅ Tests              All pass on source branch
  ⚠️ Impact             1 breaking change → 4 callers
  ⚠️ Type Safety        Return type change needs propagation
```

**Review:**
```
# Entity-scoped review
aivcs_mr({
  action: "review",
  mr_id: "mr_123",
  verdict: "request_changes",
  entity: "auth.login",
  comment: "Return type break needs a migration path — add AuthResult.fromString()"
})

# Author addresses feedback
aivcs_patch({ entity: "auth.login", source: "... add migration method ..." })
# MR auto-updates: new impact analysis, new checks

# Approve and merge
aivcs_mr({ action: "review", mr_id: "mr_123", verdict: "approve" })
aivcs_mr({ action: "merge", mr_id: "mr_123" })
```

**Difference:** A git PR is a text diff reviewed line by line. An AI-VCS MR is a semantic changeset with:
- **Per-entity ADRs** explaining why each change was made
- **Automatic impact analysis** showing what breaks and what's auto-fixable
- **Test coverage proof** linking tests to acceptance criteria
- **Entity-scoped reviews** instead of line-scoped comments
- **Semantic merge** that can auto-resolve compatible changes

A maintainer reviews an MR in 30 seconds instead of 30 minutes.

---

### Scenario 19: Tagging / Releases *(Planned)*

**Git:**
```bash
git tag v1.0.0
git tag -a v1.0.0 -m "First stable release"
```

**AI-VCS (local tier):**
Lightweight tags via `storage_meta`: `('tag:v1.0.0', '42')` mapping tag names to version numbers.

**AI-VCS (collaborative tier):**
Tags are `(name, version, branch_id)` tuples — immutable pointers to a point-in-time graph state.
```
# Tag the current state
aivcs_tag({ name: "v1.0.0", annotation: "First stable release" })

# Materialize the project as it was at v1.0.0
aivcs render --all --tag v1.0.0 --materialize

# Diff between tags — semantic, not textual
aivcs_diff({ from: "tag:v0.9.0", to: "tag:v1.0.0" })
# Returns: entities added/modified/deprecated between versions,
#          with contract changes and relationship deltas
```

---

### Scenario 20: Stash (Save Work in Progress)

**Git:**
```bash
git stash           # Save uncommitted changes
git stash pop       # Restore them
```

**AI-VCS:**

Exploration chains are the stash equivalent. Since every patch is tracked in a chain, you can:
```
# Check status — see your active exploration chains
aivcs_status()
# → exploration: 1, activeChains: [{ name: "patch: auth.login", ... }]

# Switch to something else — the exploration chain persists
# (On collaborative tier: switch branches)
aivcs_branch({ action: "switch", name: "hotfix/urgent" })

# Come back later — the exploration chain is still there
aivcs_branch({ action: "switch", name: "feature/oauth" })
aivcs_status()
# → Your exploration chain with all patches is still active
```

No explicit stash/pop needed. Exploration chains persist until committed or abandoned.

---

### Scenario 21: Contributing to a Large OSS Project *(Collaborative Tier — Planned)*

This is the scenario that makes entity-first VCS transformative. Consider a project with 50,000 entities.

**Git approach:**
```bash
git clone https://github.com/big-project/repo.git    # Download everything
# Agent must read files to find relevant code
# Agent must understand the whole file to make changes
# Agent submits PR — maintainer reviews 500-line diff
```

**AI-VCS approach:**
```
# Connect to the shared project
[storage]
backend = "postgresql"
connection = "postgresql://aivcs:pass@oss-project.example.com:5432/big-project"

# Search for relevant entities — semantic, not file browsing
aivcs_search({ query: "rate limiting for API endpoints" })
# → Finds api.rateLimiter and 3 related entities. ~2K tokens of context.

# Understand the contract
aivcs_get({ name: "api.rateLimiter", include: ["all"] })
# → Source, ADR, relationships, tests. Agent sees exactly what it needs.

# Check impact before changing anything
aivcs_whatIf({ entity: "api.rateLimiter", proposedSource: "..." })
# → 5 affected callers, 0 breaking changes. Safe to proceed.

# Create branch, make changes
aivcs_branch({ action: "create", name: "fix/rate-limit-bypass" })
aivcs_patch({ entity: "api.rateLimiter", source: "..." })
aivcs_commit({ ... })

# Open MR — maintainer gets semantic review surface
aivcs_mr({
  action: "create",
  title: "Fix rate limit bypass on batch endpoints",
  description: "..."
})
# MR auto-generates: entity changeset, impact analysis, test coverage proof
# Maintainer sees: 1 entity modified, 0 breaking changes, 2/2 AC proven, risk: low
# Reviewed and merged in minutes, not hours.
```

**Why this matters:**
- The agent used ~10K tokens of context out of a 50,000-entity project
- It never needed to read files — only entities and their relationships
- Impact analysis proved the change was safe before the maintainer saw it
- The MR is a semantic summary, not a 500-line diff
- An agent with a 100K context window can meaningfully contribute to a million-line codebase

This is not possible with git. Git requires cloning the full repo, reading files to find code, guessing at dependencies, and submitting text diffs. The context requirements are 10-100x higher.

---

## Entity Intent

Every entity has an optional `intent` field that captures the designer's motivation — why this entity exists and what problem it solves. Intent is distinct from other forms of documentation:

- **Source code** tells you WHAT the entity does (implementation).
- **ADRs** tell you WHAT WAS DECIDED (context, alternatives, consequences).
- **Intent** tells you WHY THIS EXISTS (designer motivation, problem being solved).

Intent is not populated by `aivcs ingest` — it requires human or agent enrichment. When onboarding an existing codebase, the recommended workflow is:

1. Ingest to get structural entities and relationships
2. Walk high-connectivity entities and write `intent` based on reading source + relationships
3. Prioritize entities that are called by many others (high fan-in)

**Good intent:** "Rate-limit API endpoints to prevent abuse and ensure fair resource allocation across tenants"

**Bad intent:** "This function does rate limiting" (just restates the name — adds no insight)

Set intent via `aivcs_entity`:
```
aivcs_entity({
  action: "update",
  name: "api.rateLimiter",
  intent: "Prevent API abuse by enforcing per-tenant request quotas with sliding window algorithm"
})
```

---

## Summary

### Tool Reference (13 MCP Tools)

| Tool | Purpose | Git Equivalent |
|------|---------|----------------|
| `aivcs_get` | Read entity with context (source, relationships, intent) | `cat file` + grep |
| `aivcs_list` | List entities with filters (kind, state) | `ls` / `find` |
| `aivcs_search` | Semantic search | `git grep` (but semantic) |
| `aivcs_history` | Entity or project history, with diff | `git log`, `git diff` |
| `aivcs_whatIf` | Impact analysis | *(no equivalent)* |
| `aivcs_patch` | Edit entity source (tracked) | Edit file in working copy |
| `aivcs_commit` | Full commit pipeline with ADR, author | `git commit` |
| `aivcs_entity` | CRUD + intent: create, update, rename, deprecate, delete | `git add`, `git rm`, `git mv` |
| `aivcs_relate` | Create or delete entity relationships | *(no equivalent)* |
| `aivcs_relationships` | Query relationships for an entity | *(no equivalent)* |
| `aivcs_abandon` | Discard uncommitted work | `git checkout -- .` |
| `aivcs_render` | Generate files from graph | *(files always exist in git)* |
| `aivcs_status` | Project health + dirty entities | `git status` |

**CLI-only tools** (not available via MCP):

| Tool | Purpose |
|------|---------|
| `aivcs ingest` | Import files into graph (recursive, with parsing) |
| `aivcs drift` | Detect filesystem drift from graph snapshots |

### Collaborative Tier Additional Tools

| Tool | Purpose | Git/GitHub Equivalent |
|------|---------|----------------------|
| `aivcs_branch` | Create, switch, list, delete branches | `git branch`, `git checkout` |
| `aivcs_merge` | Semantic three-way merge | `git merge` (but semantic) |
| `aivcs_mr` | Create, review, merge MRs | GitHub Pull Requests (but semantic) |

### Key Mental Model Shifts from Git

1. **Think entities, not files.** Files are derived views.
2. **The graph is the working copy.** `aivcs_patch` replaces editing files.
3. **Exploration chains are your staging area.** Every mutation is tracked, rollback is free.
4. **Commits are ceremonies.** ADR + tests + validation. Intentionally heavy.
5. **Impact analysis before you commit.** `whatIf` tells you what breaks.
6. **Merge is semantic, not textual.** The system understands contracts.
7. **MRs are self-documenting.** ADRs, impact analysis, and test coverage are built in.
8. **Context is minimal.** You only need the entities you're touching, not the whole project.
9. **Every entity has intent.** Source is what, ADR is how, intent is why.
