# Patch-First, Render-Rarely Pipeline Spec (Entity-First, AI-Only)

**Purpose**  
Enable AI agents to edit large codebases safely by treating the graph as the only write authority, while minimizing file churn and preserving comment semantics.

**Definitions**  
Graph: the authoritative store of entities, relationships, ADRs, and snapshots.  
Snapshot: the rendered content of a file held in memory or storage, derived from the graph.  
Materialized file: a snapshot written to disk for external tools.  
Drift: a materialized file whose content does not match the snapshot hash.

---

**Core Invariants**
1. Only the graph accepts writes.  
2. Files are derived views that may be deleted and regenerated.  
3. External file edits do not update the graph unless explicitly ingested.  
4. Comments are part of entity source and carry placement constraints.  
5. If constraints cannot be preserved, require explicit override and mark low confidence.

---

**Minimal Data Model Additions**
1. Entity fields  
`source_text`: full entity source including attached comments.  
`source_span`: byte range in snapshot for the entity.  
`file_id`: owning file.

2. Comment fields  
`text`, `span`, `owner`: entity or file.  
`placement`: `file_header`, `next_line`, `inline`, `trailing`, `doc`.  
`constraint`: `must_be_top`, `must_be_adjacent`, `must_be_same_line`.

3. Snapshot fields  
`file_id`, `content`, `hash`.  
`span_index`: byte range to entity or file-scope mapping.

---

**File States**
1. `missing`: no snapshot, no file.  
2. `snapshot_only`: snapshot exists, no file.  
3. `materialized`: file exists and matches snapshot hash.  
4. `drifted`: file exists and does not match snapshot hash.

---

**Lifecycle**

1. Graph-only stage  
AI creates or edits entities and relationships. No files are required.

2. First materialization  
Triggered by tests, build, commit, or explicit file render.  
Render to snapshot, build span index, apply comment constraints, optionally write to disk.

3. Patch-first edits  
Default edit path. Patch only changed entity spans into snapshot and update indices.

---

**Patch Algorithm (Default)**
1. Ensure snapshot exists for the file. If missing, render once.  
2. Preflight constraints for the edited span.  
3. Replace the entity span with new `source_text`.  
4. Update downstream offsets in `span_index`.  
5. Reparse only the changed region and re-anchor comments in that region.  
6. If constraints fail, require explicit override and mark low confidence.  
7. Materialize only if an external tool requires the file.

---

**Materialization Rules**
Materialize only when required for external execution or explicit request.
1. `aivcs test`  
2. `aivcs build`  
3. `aivcs commit`  
4. `aivcs render` or `aivcs file get`

Materialization never updates the graph.

---

**Drift Detection and Ingest**
1. On every materialization, store file hash.  
2. If file hash changes, mark file as `drifted`.  
3. Block commit until drift is resolved or explicitly ingested.  
4. `aivcs ingest <path>` reparses file and updates graph with low confidence unless overridden.

---

**Comment Handling**
1. Comments are included in `source_text`.  
2. Comments also store placement constraints.  
3. Renderer must preserve placement constraints.  
4. Constraint failures require explicit override and are recorded as low confidence.

---

**Validation and Confidence**
1. Every edit records `provenance` and `confidence`.  
2. Constraint overrides downgrade confidence.  
3. Low-confidence changes can be blocked by policy or require explicit approval.

---

**MCP Tool Behaviors**

1. `aivcs_patch`  
Input: `entity_id`, `new_source`, `options`  
Behavior: patch-first algorithm.  
Output: updated spans, constraints status, confidence.

2. `aivcs_render`  
Input: `path_or_entity`  
Behavior: render snapshot only, no disk write unless `--materialize`.  
Output: snapshot content, hash.

3. `aivcs_materialize`  
Input: `path_or_entity`  
Behavior: write snapshot to disk if not drifted.  
Output: path, hash.

4. `aivcs_ingest`  
Input: `path`, `override`  
Behavior: parse file into graph, mark low confidence unless override.  
Output: entities updated, confidence summary.

5. `aivcs_get_file`  
Behavior: returns snapshot content if available, else renders snapshot.  
No implicit ingest.

6. `aivcs_set_file`  
Behavior: alias for `aivcs_ingest` with explicit intent.

---

**Failure Modes**
1. Constraint violation without override: block.  
2. Drifted file without ingest: block commit.  
3. Missing snapshot when patching: render snapshot first.  
4. Parser uncertainty or ambiguous anchors: mark low confidence or require override.

