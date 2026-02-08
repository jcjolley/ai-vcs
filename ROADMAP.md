# AI-VCS Roadmap: Collaborative Tier

**Status:** Not yet implemented
**Prerequisites:** Phases 1-9 complete (see [ARCHITECTURE.md](ARCHITECTURE.md))
**Storage:** PostgreSQL + pgvector (PostgresStorage backend exists, collaborative features do not)

This document describes the planned collaborative features for AI-VCS: branching, merge requests, semantic merge, and multi-agent real-time coordination.

---

## Implementation Phase

### Phase 10: Collaborative Tier (PostgreSQL + pgvector)
*References: Collaborative Feature Tier section*

1. `PostgresStorage` implementation behind existing `Storage` trait
2. pgvector integration (replace brute-force cosine with HNSW index)
3. Branch schema + copy-on-write entity resolution
4. Branch-scoped chains, snapshots, and embeddings
5. Semantic three-way merge (fast-forward, auto-merge, conflict detection)
6. Merge Request schema + auto-checks (impact analysis, AC coverage, type safety)
7. `aivcs_branch` and `aivcs_mr` MCP tools
8. LISTEN/NOTIFY real-time coordination
9. Advisory locks for concurrent entity patching
10. Agent session tracking


---

## Collaborative Feature Tier (PostgreSQL + pgvector)

The MVP uses SQLite for single-agent local-first operation. This section specifies the collaborative tier: what becomes possible when the storage backend is PostgreSQL + pgvector. These features are designed together because they're interdependent — branching enables MRs, MRs require cross-branch impact analysis, and remote access makes multi-agent collaboration real.

**Why this matters for open source:** Entity-first VCS solves the context window problem for contributing agents. An agent doesn't need to read 10,000 files to contribute to a large project. It searches the entity graph semantically, sees only the entities it needs, makes changes with documented intent (ADR), and opens an MR with automatic impact analysis. A maintainer reviews semantic changes, not 500-line file diffs. The project could have 100,000 entities and a contributing agent only needs context on the 5 it's modifying plus their immediate dependency graph.

### Storage Backend Abstraction

The existing `trait Storage` abstracts storage operations. The PostgreSQL tier adds `PostgresStorage` behind the same trait:

```toml
# config.toml — local mode
[storage]
backend = "sqlite"
db_path = ".aivcs/aivcs.db"

# config.toml — collaborative mode
[storage]
backend = "postgresql"
connection = "postgresql://aivcs:pass@host:5432/myproject"
```

Core logic, MCP tools, parsers, renderers — completely unchanged. Only the storage implementation differs. Branch/merge/MR features are gated on `backend = "postgresql"` — they return `AivcsError::NotSupported` on SQLite.

### 1. Branch-Aware File Snapshots

File snapshots need branch scoping. On branch `feature/oauth`, the rendered `src/auth/login.ts` includes the branch's version of `auth.login`, not main's.

```sql
-- file_snapshots gains branch_id as part of its PK
CREATE TABLE file_snapshots (
    branch_id       TEXT NOT NULL REFERENCES branches(id) ON DELETE CASCADE,
    file_path       TEXT NOT NULL,
    content         TEXT NOT NULL,
    hash            TEXT NOT NULL,
    preamble        TEXT,
    state           TEXT NOT NULL DEFAULT 'snapshot_only' CHECK (state IN (
                        'missing', 'snapshot_only', 'materialized', 'drifted'
                    )),
    generated       INTEGER NOT NULL DEFAULT 0,
    rendered_at     TIMESTAMPTZ NOT NULL,
    materialized_at TIMESTAMPTZ,
    PRIMARY KEY (branch_id, file_path)
);

CREATE INDEX idx_snapshots_branch_state ON file_snapshots(branch_id, state);
```

**Rendering on branch B:**
1. Resolve all entities for the file using branch entity resolution (see Branching below)
2. Cache snapshot with `(branch_id, file_path)` key
3. If a branch entity changes, invalidate that branch's snapshot only

**Lazy staleness:** If main commits changes to entities that branch B hasn't overridden, B's snapshot for that file is technically stale. But since rendering always resolves entities fresh via the branch resolution chain, this is self-correcting — the next render on B produces the correct snapshot. No cross-branch invalidation needed.

### 2. Branching: Copy-on-Write Entity Overlay

Branches are cheap because they only store entities that differ from their parent. Unchanged entities resolve through the parent chain.

```sql
CREATE TABLE branches (
    id              TEXT PRIMARY KEY,
    name            TEXT UNIQUE NOT NULL,        -- "main", "feature/oauth"
    parent_id       TEXT REFERENCES branches(id),-- branched from (null for main)
    base_version    INTEGER NOT NULL,            -- storage_meta.version at branch point
    head_version    INTEGER NOT NULL,            -- latest committed version on this branch
    created_at      TIMESTAMPTZ NOT NULL,
    created_by      TEXT                         -- agent ID
);
-- Seed: INSERT INTO branches VALUES ('br_main', 'main', NULL, 0, 0, now(), NULL);

-- Entity overrides: only stores entities that differ from parent branch
CREATE TABLE branch_entities (
    branch_id       TEXT NOT NULL REFERENCES branches(id) ON DELETE CASCADE,
    entity_id       TEXT NOT NULL,
    name            TEXT NOT NULL,
    kind            TEXT NOT NULL,
    parent_id       TEXT,
    source          TEXT,
    state           TEXT NOT NULL,
    version_ns      TEXT,
    file_path       TEXT,
    leading_comments  TEXT,
    trailing_comments TEXT,
    modified_at     TIMESTAMPTZ NOT NULL,
    version         INTEGER NOT NULL,            -- branch-local version when override was created
    PRIMARY KEY (branch_id, entity_id)
);

-- Relationship overrides with tombstone support
CREATE TABLE branch_relationships (
    branch_id       TEXT NOT NULL REFERENCES branches(id) ON DELETE CASCADE,
    from_id         TEXT NOT NULL,
    to_id           TEXT NOT NULL,
    type            TEXT NOT NULL,
    ordinal         INTEGER NOT NULL DEFAULT 0,
    metadata        JSONB,
    deleted         BOOLEAN NOT NULL DEFAULT false, -- tombstone: relationship removed on this branch
    PRIMARY KEY (branch_id, from_id, to_id, type, ordinal)
);

CREATE INDEX idx_branch_entities_name ON branch_entities(branch_id, name);
```

**Entity resolution (reading entity X on branch B):**
```
resolve(entity_id, branch_id):
  1. SELECT * FROM branch_entities WHERE branch_id = B AND entity_id = X
     → if found: return it (branch override)
  2. branch = SELECT parent_id FROM branches WHERE id = B
     → if branch.parent_id is not null: return resolve(X, branch.parent_id)
  3. SELECT * FROM entities WHERE id = X
     → return trunk entity (or null if not found)
```

This is recursive copy-on-write. A branch with 3 changes out of 5,000 entities stores 3 rows, not 5,000.

**Writing on a branch:**

`aivcs_patch` on branch B:
1. Resolve entity X using branch resolution
2. If X not yet in `branch_entities` for B: copy current resolved state → INSERT into `branch_entities`
3. Apply patch to the `branch_entities` row
4. Relationships: same copy-on-write into `branch_relationships`
5. Mark deleted relationships with `deleted = true` (tombstone, not actual DELETE)

**Branch tools:**
```
aivcs_branch({ action: "create", name: "feature/oauth", from?: "main" })
aivcs_branch({ action: "switch", name: "feature/oauth" })
aivcs_branch({ action: "list" })
aivcs_branch({ action: "delete", name: "feature/oauth", force?: bool })
```

### 3. Branch-Scoped Chains

Chains belong to a branch. An exploration chain on `feature/oauth` doesn't appear in `aivcs_status` on `main`.

```sql
ALTER TABLE chains ADD COLUMN branch_id TEXT NOT NULL DEFAULT 'br_main' REFERENCES branches(id);
CREATE INDEX idx_chains_branch ON chains(branch_id, phase);
```

`aivcs_status` filters by current branch. `aivcs_history` in project-log mode shows only the current branch's committed chains.

**Chain scope rules:**
- Exploration chains are tied to a branch — they can't move between branches
- Transaction chains commit on their branch only
- Propagation chains (ingests) target a specific branch
- Merge chains (see below) span two branches

### 4. Merge Chains

A merge is a first-class operation with its own chain type, recording what happened and why.

```sql
-- Chain type gains 'merge'
-- CHECK (type IN ('transaction', 'propagation', 'exploration', 'merge'))

CREATE TABLE merge_metadata (
    chain_id        TEXT PRIMARY KEY REFERENCES chains(id) ON DELETE CASCADE,
    source_branch   TEXT NOT NULL REFERENCES branches(id),
    target_branch   TEXT NOT NULL REFERENCES branches(id),
    mr_id           TEXT REFERENCES merge_requests(id),  -- linked MR (if any)
    strategy        TEXT NOT NULL CHECK (strategy IN ('auto', 'manual', 'mixed')),
    auto_resolved   INTEGER NOT NULL DEFAULT 0,          -- entities auto-merged
    manual_resolved INTEGER NOT NULL DEFAULT 0           -- entities manually resolved
);
```

**Semantic three-way merge:**

When merging branch A into main:

```
For each entity E overridden on branch A (in branch_entities):
    base    = entity state at A.base_version (from entity_snapshots)
    theirs  = entity state on main (current trunk)
    ours    = entity state on branch A (branch_entities override)

    if theirs == base:
        → main hasn't changed E since branch point
        → fast-forward: apply ours to main (trivial merge)
    elif ours == base:
        → branch hasn't actually changed E (override is identical to base)
        → skip (no-op)
    else:
        → both sides changed E — need semantic merge
        → run whatIf(E, ours.source) against theirs to assess compatibility
        → if no breaking contract changes AND changes are in different aspects:
            auto-merge (combine signature changes + body changes)
        → else:
            conflict — require manual resolution
```

**What "different aspects" means:**
The entity graph knows more than text. It can detect:
- Signature change vs body-only change (parameter list vs implementation)
- Additive change vs breaking change (new optional param vs removed param)
- Documentation change vs logic change (leading_comments vs source)

If branch A added a parameter and branch B fixed a bug in the body, the source texts conflict at the text level but are semantically compatible. AI-VCS can auto-merge them because it understands the contract boundaries. Git can never do this.

### 5. Branch-Aware Semantic Search (pgvector)

Embeddings need branch resolution. Search on branch B should find branch B's version of entities, not main's.

```sql
-- Embeddings gain branch_id
CREATE TABLE entity_embeddings (
    entity_id       TEXT NOT NULL,
    branch_id       TEXT NOT NULL REFERENCES branches(id) ON DELETE CASCADE,
    embedding       vector(384) NOT NULL,
    updated_at      TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (entity_id, branch_id)
);

-- HNSW index for fast ANN search
CREATE INDEX idx_embeddings_vector ON entity_embeddings
    USING hnsw (embedding vector_cosine_ops);
```

**Branch-aware search query:**
```sql
-- Search on branch B: prefer B's embeddings, fall back to main
WITH branch_embeddings AS (
    SELECT entity_id, embedding
    FROM entity_embeddings
    WHERE branch_id = $branch_id
    UNION ALL
    SELECT entity_id, embedding
    FROM entity_embeddings
    WHERE branch_id = 'br_main'
      AND entity_id NOT IN (
          SELECT entity_id FROM entity_embeddings WHERE branch_id = $branch_id
      )
)
SELECT entity_id, embedding <=> $query_vector AS distance
FROM branch_embeddings
ORDER BY distance
LIMIT $limit;
```

Branch-modified entities get updated embeddings in `branch_entities` + `entity_embeddings` for the branch. Unmodified entities share main's embeddings. The CTE merges them with branch-wins priority.

### 6. Merge Requests

This is where entity-first VCS transforms collaboration. A Merge Request in AI-VCS is fundamentally different from a Pull Request in git.

**A git PR is:** a diff of text files, reviewed line by line, with comments attached to lines.

**An AI-VCS MR is:** a semantic changeset with documented intent, automatic impact analysis, proven test coverage, and entity-scoped review.

```sql
CREATE TABLE merge_requests (
    id              TEXT PRIMARY KEY,
    source_branch   TEXT NOT NULL REFERENCES branches(id),
    target_branch   TEXT NOT NULL REFERENCES branches(id),
    title           TEXT NOT NULL,
    description     TEXT,
    status          TEXT NOT NULL DEFAULT 'draft' CHECK (status IN (
                        'draft', 'open', 'reviewing', 'approved', 'merged', 'closed'
                    )),
    author          TEXT NOT NULL,               -- agent or human ID
    created_at      TIMESTAMPTZ NOT NULL,
    updated_at      TIMESTAMPTZ NOT NULL,
    merged_at       TIMESTAMPTZ,
    merged_by       TEXT,
    merge_chain_id  TEXT REFERENCES chains(id)   -- the merge chain (set when merged)
);

CREATE TABLE mr_reviews (
    id              TEXT PRIMARY KEY,
    mr_id           TEXT NOT NULL REFERENCES merge_requests(id) ON DELETE CASCADE,
    reviewer        TEXT NOT NULL,               -- agent or human ID
    verdict         TEXT NOT NULL CHECK (verdict IN (
                        'approve', 'request_changes', 'comment'
                    )),
    comment         TEXT,
    entity_id       TEXT,                        -- scoped to specific entity (null = general)
    created_at      TIMESTAMPTZ NOT NULL
);

CREATE TABLE mr_checks (
    id              TEXT PRIMARY KEY,
    mr_id           TEXT NOT NULL REFERENCES merge_requests(id) ON DELETE CASCADE,
    check_type      TEXT NOT NULL CHECK (check_type IN (
                        'impact_analysis', 'test_coverage', 'ac_coverage',
                        'type_safety', 'breaking_changes', 'custom'
                    )),
    status          TEXT NOT NULL CHECK (status IN ('pending', 'passed', 'failed', 'warning')),
    summary         TEXT NOT NULL,               -- human-readable one-liner
    details         JSONB,                       -- check-specific structured results
    run_at          TIMESTAMPTZ NOT NULL
);

CREATE INDEX idx_mr_source ON merge_requests(source_branch);
CREATE INDEX idx_mr_target ON merge_requests(target_branch);
CREATE INDEX idx_mr_status ON merge_requests(status);
CREATE INDEX idx_mr_reviews ON mr_reviews(mr_id);
CREATE INDEX idx_mr_checks ON mr_checks(mr_id);
```

#### MR Content: What an Agent or Human Sees

When an MR is opened, the system auto-generates a rich summary. This is the core of the collaboration model.

**Entity Changeset** (replaces file diff):
```
entities:
  added:
    - auth.oauth          (function)  — "Handle OAuth 2.0 authorization flow"
    - auth.oauthCallback  (function)  — "Process OAuth provider callback"
    - auth.OAuthConfig    (type)      — "Configuration for OAuth providers"
  modified:
    - auth.login          (function)  — added optional `provider` parameter
  deprecated: []
  deleted: []
```

Each entry links to the entity's ADR (why it was changed), acceptance criteria (what "done" means), and test_proves (proof it's tested).

**Semantic Diff** (per modified entity):
```
auth.login:
  signature:
    before: login(user: string, pass: string): string
    after:  login(user: string, pass: string, provider?: OAuthProvider): AuthResult
    changes:
      - parameter added: provider (optional, non-breaking)
      - return type changed: string → AuthResult (BREAKING)
  relationships:
    added:   consumes → OAuthProvider, produces → AuthResult
    removed: produces → string
  adr: "Support OAuth providers alongside password auth"
  test_coverage: 3/3 acceptance criteria proven
```

**Impact Analysis** (automatic cross-branch whatIf):
```
impact:
  breaking_changes: 1
    - auth.login return type changed (string → AuthResult)
      affected_callers: 4 (routes.authHandler, middleware.requireAuth, ...)
      auto_fixable: 3 (return type unwrap)
      requires_manual: 1 (middleware.requireAuth uses string comparison)
  non_breaking_changes: 1
    - auth.login new optional parameter (no callers affected)
  risk_score: 0.45 (medium)
  risk: "medium — 1 breaking change affects 4 callers, 1 requires manual fix"
```

**Auto-Generated Checks:**
```
checks:
  ✅ ac_coverage      — All acceptance criteria have test_proves coverage
  ✅ test_coverage    — All tests pass on source branch
  ⚠️ impact_analysis  — 1 breaking change, 4 affected callers
  ⚠️ type_safety      — Return type change requires caller updates
  ✅ no_drift         — No drifted files on source branch
```

#### MR Tool Contract

```
aivcs_mr({
    action: "create" | "get" | "update" | "review" | "merge" | "close" | "list",

    --- create ---
    source?: string,         -- source branch name (default: current branch)
    target?: string,         -- target branch name (default: main)
    title?: string,
    description?: string,

    --- get ---
    mr_id?: string,          -- MR to fetch (with full changeset + checks)

    --- update ---
    mr_id?: string,
    title?: string,
    description?: string,
    status?: string,         -- "draft" → "open", "open" → "reviewing", etc.

    --- review ---
    mr_id?: string,
    verdict?: string,        -- "approve", "request_changes", "comment"
    comment?: string,
    entity?: string,         -- scope review to specific entity (optional)

    --- merge ---
    mr_id?: string,
    strategy?: string,       -- "auto" | "manual" (default: "auto")

    --- list ---
    status?: string,         -- filter by status
    author?: string,         -- filter by author
    branch?: string,         -- filter by source or target branch
})
```

**`aivcs_mr` create behavior:**
1. Create MR record
2. Compute entity changeset (diff branch_entities against target)
3. Run all auto-checks:
   - Impact analysis (whatIf for each modified entity against target branch)
   - AC coverage (all ADRs have test_proves)
   - Test pass status (run tests on source branch)
   - Type safety (no dangling type references)
   - Breaking change detection
4. Store check results
5. Return MR with full summary

**`aivcs_mr` get behavior:**
Returns the full MR view described above. This is what both agents and humans see. For an agent with a small context window, this is a complete, self-contained description of the proposed changes — no need to read thousands of lines of diff.

**`aivcs_mr` merge behavior:**
1. Verify status is "approved" (at least one approve review, no pending request_changes)
2. Re-run all checks (state may have changed since MR was opened)
3. Perform semantic three-way merge (see Merge Chains above)
4. If conflicts: return conflict list, set status to "reviewing"
5. If clean: create merge chain, apply changes to target, set status to "merged"

#### MR Rendering for Different Audiences

**For AI agents (MCP tool response):**
The JSON response from `aivcs_mr get` contains everything: entity changeset, semantic diffs, impact analysis, checks, reviews. An agent can review an MR without loading the full project — the MR is self-contained context.

**For humans (CLI / web UI):**
```
aivcs mr show mr_123

  MR #123: Add OAuth Support
  feature/oauth → main | by agent-claude-7 | 2 days ago
  Status: reviewing (1 approve, 1 request_changes)

  Changeset:
    + auth.oauth          (function)   — OAuth 2.0 authorization flow
    + auth.oauthCallback  (function)   — OAuth callback handler
    + auth.OAuthConfig    (type)       — Provider configuration
    ~ auth.login          (function)   — added provider param, changed return type

  Checks:
    ✅ AC Coverage        All 5 criteria proven
    ✅ Tests              All pass
    ⚠️ Impact             1 breaking change → 4 callers
    ⚠️ Type Safety        Return type change needs propagation

  Reviews:
    ✅ agent-riker: "Approve — clean separation of concerns"
    ❌ agent-bill:  "Request changes on auth.login — return type break
                     needs a migration path" (scoped to auth.login)
```

**For web UI (future):**
Render file diffs as a compatibility view (materialize both branches, diff the files). But the primary review surface is always the semantic view — entity cards, relationship graphs, impact summaries. The file diff is a derived convenience, not the source of truth.

#### Why This Changes OSS

Consider a project with 50,000 entities. An agent with a 100K context window wants to fix a bug:

1. `aivcs_search({ query: "rate limiting for API endpoints" })` → finds `api.rateLimiter` and 3 related entities
2. `aivcs_get({ name: "api.rateLimiter", include: ["all"] })` → sees source, ADR, relationships, tests. ~2K tokens.
3. `aivcs_whatIf({ entity: "api.rateLimiter", proposedSource: "..." })` → sees 5 affected callers. ~1K tokens.
4. Creates branch, patches, commits, opens MR. Total context used: ~10K tokens.

The agent never needed to see the other 49,995 entities. The graph gave it exactly the context it needed. The MR gives the maintainer a semantic review surface. The impact analysis proves the change is safe. The test_proves prove the criteria are met.

This is not possible with git. A git-based agent would need to clone the repo, read files to find the relevant code, guess at dependencies by grepping imports, and submit a PR that the maintainer reviews line by line. The context requirements are 10-100x higher.

### Multi-Agent Real-Time Coordination

With PostgreSQL as the shared backend, agents can coordinate in real time:

```sql
-- Agent sessions: who's working on what
CREATE TABLE agent_sessions (
    agent_id        TEXT PRIMARY KEY,
    branch_id       TEXT REFERENCES branches(id),
    connected_at    TIMESTAMPTZ NOT NULL,
    last_active     TIMESTAMPTZ NOT NULL,
    status          TEXT NOT NULL DEFAULT 'active' CHECK (status IN (
                        'active', 'idle', 'disconnected'
                    ))
);

-- Add agent identity to chains
ALTER TABLE chains ADD COLUMN agent_id TEXT;
```

**LISTEN/NOTIFY for real-time events:**
```sql
-- Emitted by the system:
NOTIFY aivcs_chain_committed, '{"chain_id":"tx_abc","branch":"main","entities":["auth.login"],"agent":"claude-7"}';
NOTIFY aivcs_mr_opened,       '{"mr_id":"mr_123","source":"feature/oauth","author":"claude-7"}';
NOTIFY aivcs_mr_reviewed,     '{"mr_id":"mr_123","reviewer":"riker","verdict":"approve"}';
NOTIFY aivcs_entity_locked,   '{"entity":"auth.login","branch":"feature/oauth","agent":"claude-7"}';
NOTIFY aivcs_drift_detected,  '{"path":"src/auth/login.ts","branch":"main"}';

-- Agents subscribe:
LISTEN aivcs_chain_committed;
LISTEN aivcs_mr_reviewed;
```

Agents become aware of each other's work without polling. When Agent A commits changes to `auth.login` on main, Agent B (working on a branch that touches `auth.login`) gets notified and can proactively rebase.

**Entity-level advisory locks:**
```sql
-- When aivcs_patch starts on a branch:
SELECT pg_advisory_lock(hashtext(entity_id || branch_id));
-- ... apply patch ...
SELECT pg_advisory_unlock(hashtext(entity_id || branch_id));
```

Prevents two agents from patching the same entity on the same branch simultaneously. Different branches: no lock contention (they write to different `branch_entities` rows).

---

*"Someone has to build the infrastructure. Might as well be me." — Bill*
