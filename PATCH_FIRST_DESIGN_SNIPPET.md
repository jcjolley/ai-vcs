# Patch-First, Render-Rarely (Design Snippet)

AI-VCS is entity-first, but that does not mean files are constantly re-rendered. The graph remains the only write authority. Files are derived views used for external tools and can be deleted and regenerated at any time.

Edits are applied with a patch-first algorithm. Each entity stores its full source text, including attached comments, and a byte span in a file snapshot. When an entity changes, only its span is replaced in the snapshot. Everything else remains verbatim. This avoids format churn and preserves comment placement.

Rendering is rare. The system materializes files only when required for testing, building, committing, or explicit requests. External edits never update the graph unless explicitly ingested.

Comments are part of entity source and also carry placement constraints. If a change would violate a constraint, the system blocks the change or requires an explicit override and marks the edit low confidence.

