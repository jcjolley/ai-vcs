/**
 * Graph Engine - Traversals and queries on the entity/type graph
 *
 * Provides operations for:
 * - Finding related entities
 * - Traversing call graphs
 * - Type dependency analysis
 * - Data flow tracing
 */

import type { Storage } from '../storage/lance.js';
import type {
  Entity,
  TypeNode,
  Relationship,
  RelationshipType,
  EntityWithContext
} from '../types/index.js';
import {
  getEntityById,
  getEntityByName,
  listEntities
} from '../storage/entities.js';
import {
  getTypeNodeById
} from '../storage/types.js';
import {
  getOutgoingRelationships,
  getIncomingRelationships
} from '../storage/relationships.js';
import {
  getLatestADR
} from '../storage/adrs.js';

export interface TraversalOptions {
  /** Maximum depth to traverse (default: 3, max: 10) */
  maxDepth?: number;

  /** Relationship types to follow */
  relationshipTypes?: RelationshipType[];

  /** Direction: 'outgoing', 'incoming', or 'both' */
  direction?: 'outgoing' | 'incoming' | 'both';

  /** Include the starting entity in results */
  includeStart?: boolean;
}

export interface TraversalResult {
  entityId: string;
  entity?: Entity;
  depth: number;
  path: string[];
  relationship?: Relationship;
}

export interface DataFlowEdge {
  typeId: string;
  type?: TypeNode;
  label?: string;
  index?: number;
  optional?: boolean;
}

export interface EntityDataFlow {
  consumes: DataFlowEdge[];
  produces: DataFlowEdge | null;
  throws: DataFlowEdge[];
}

/**
 * Get entity with full context including relationships
 */
export async function getEntityWithContext(
  storage: Storage,
  nameOrId: string,
  options: {
    includeSource?: boolean;
    includeCallers?: boolean;
    includeCallees?: boolean;
    includeTests?: boolean;
    includeADR?: boolean;
    depth?: number;
  } = {}
): Promise<EntityWithContext | null> {
  // Try by ID first, then by name
  let entity = await getEntityById(storage, nameOrId);
  if (!entity) {
    entity = await getEntityByName(storage, nameOrId);
  }
  if (!entity) return null;

  const context: EntityWithContext = { ...entity };

  // Get data flow
  const dataFlow = await getEntityDataFlow(storage, entity.id);
  context.consumes = dataFlow.consumes.map(c => ({
    id: c.typeId,
    kind: c.type?.kind ?? 'unknown',
    label: c.label,
    index: c.index,
    optional: c.optional
  }));
  context.produces = dataFlow.produces ? {
    id: dataFlow.produces.typeId,
    kind: dataFlow.produces.type?.kind ?? 'unknown'
  } : undefined;
  context.throws = dataFlow.throws.map(t => ({
    id: t.typeId,
    kind: t.type?.kind ?? 'unknown'
  }));

  // Get acceptance criteria from latest ADR
  if (options.includeADR !== false) {
    const adr = await getLatestADR(storage, entity.id);
    if (adr) {
      context.acceptance_criteria = adr.acceptance_criteria;
    }
  }

  // Get callers
  if (options.includeCallers) {
    const callers = await getCallers(storage, entity.id, options.depth ?? 1);
    context.callers = callers.map(c => ({
      id: c.entityId,
      name: c.entity?.name ?? '',
      kind: c.entity?.kind ?? 'function'
    }));
  }

  // Get tests
  if (options.includeTests) {
    const tests = await getTests(storage, entity.id);
    context.tests = tests.map(t => ({
      id: t.entityId,
      name: t.entity?.name ?? '',
      kind: 'test'
    }));
  }

  // Include source if requested (default true)
  if (options.includeSource === false) {
    context.source = null;
  }

  return context;
}

/**
 * Get data flow edges for an entity
 */
export async function getEntityDataFlow(
  storage: Storage,
  entityId: string
): Promise<EntityDataFlow> {
  const consumes: DataFlowEdge[] = [];
  let produces: DataFlowEdge | null = null;
  const throws: DataFlowEdge[] = [];

  const outgoing = await getOutgoingRelationships(storage, entityId, {
    type: ['consumes', 'produces', 'throws']
  });

  for (const rel of outgoing) {
    const type = await getTypeNodeById(storage, rel.to_id);
    const edge: DataFlowEdge = {
      typeId: rel.to_id,
      type: type ?? undefined,
      label: rel.metadata.label as string | undefined,
      index: rel.metadata.index as number | undefined,
      optional: rel.metadata.optional as boolean | undefined
    };

    switch (rel.type) {
      case 'consumes':
        consumes.push(edge);
        break;
      case 'produces':
        produces = edge;
        break;
      case 'throws':
        throws.push(edge);
        break;
    }
  }

  // Sort consumes by index
  consumes.sort((a, b) => (a.index ?? 0) - (b.index ?? 0));

  return { consumes, produces, throws };
}

/**
 * Get entities that call this entity
 */
export async function getCallers(
  storage: Storage,
  entityId: string,
  depth: number = 1
): Promise<TraversalResult[]> {
  return traverse(storage, entityId, {
    maxDepth: depth,
    relationshipTypes: ['calls'],
    direction: 'incoming'
  });
}

/**
 * Get entities that this entity calls
 */
export async function getCallees(
  storage: Storage,
  entityId: string,
  depth: number = 1
): Promise<TraversalResult[]> {
  return traverse(storage, entityId, {
    maxDepth: depth,
    relationshipTypes: ['calls'],
    direction: 'outgoing'
  });
}

/**
 * Get test entities for an entity
 */
export async function getTests(
  storage: Storage,
  entityId: string
): Promise<TraversalResult[]> {
  return traverse(storage, entityId, {
    maxDepth: 1,
    relationshipTypes: ['tested_by'],
    direction: 'incoming'
  });
}

/**
 * Get entities that consume a type
 */
export async function getTypeConsumers(
  storage: Storage,
  typeId: string
): Promise<TraversalResult[]> {
  return traverse(storage, typeId, {
    maxDepth: 1,
    relationshipTypes: ['consumes'],
    direction: 'incoming'
  });
}

/**
 * Get entities that produce a type
 */
export async function getTypeProducers(
  storage: Storage,
  typeId: string
): Promise<TraversalResult[]> {
  return traverse(storage, typeId, {
    maxDepth: 1,
    relationshipTypes: ['produces'],
    direction: 'incoming'
  });
}

/**
 * Traverse the graph from a starting node
 */
export async function traverse(
  storage: Storage,
  startId: string,
  options: TraversalOptions = {}
): Promise<TraversalResult[]> {
  const maxDepth = Math.min(options.maxDepth ?? 3, 10);
  const direction = options.direction ?? 'outgoing';
  const results: TraversalResult[] = [];
  const visited = new Set<string>();

  async function dfs(
    nodeId: string,
    depth: number,
    path: string[]
  ): Promise<void> {
    if (depth > maxDepth) return;
    if (visited.has(nodeId)) return;

    visited.add(nodeId);

    // Get relationships based on direction
    let relationships: Relationship[] = [];

    if (direction === 'outgoing' || direction === 'both') {
      const outgoing = await getOutgoingRelationships(storage, nodeId, {
        type: options.relationshipTypes
      });
      relationships = relationships.concat(outgoing);
    }

    if (direction === 'incoming' || direction === 'both') {
      const incoming = await getIncomingRelationships(storage, nodeId, {
        type: options.relationshipTypes
      });
      relationships = relationships.concat(incoming);
    }

    for (const rel of relationships) {
      const nextId = direction === 'incoming' ? rel.from_id : rel.to_id;
      if (visited.has(nextId)) continue;

      // Try to get entity for this node
      const entity = await getEntityById(storage, nextId);

      results.push({
        entityId: nextId,
        entity: entity ?? undefined,
        depth,
        path: [...path, nextId],
        relationship: rel
      });

      // Continue traversal
      await dfs(nextId, depth + 1, [...path, nextId]);
    }
  }

  await dfs(startId, 1, [startId]);

  // Optionally include start
  if (options.includeStart) {
    const startEntity = await getEntityById(storage, startId);
    results.unshift({
      entityId: startId,
      entity: startEntity ?? undefined,
      depth: 0,
      path: [startId]
    });
  }

  return results;
}

/**
 * Find all entities that would be affected by changing a type
 */
export async function findTypeUsages(
  storage: Storage,
  typeId: string,
  options: { maxDepth?: number } = {}
): Promise<TraversalResult[]> {
  const consumers = await traverse(storage, typeId, {
    maxDepth: options.maxDepth ?? 3,
    relationshipTypes: ['consumes', 'produces', 'throws', 'type_param'],
    direction: 'incoming'
  });

  return consumers;
}

/**
 * Trace data flow between two entities
 */
export async function traceDataFlow(
  storage: Storage,
  fromEntityId: string,
  toEntityId: string,
  options: { maxDepth?: number } = {}
): Promise<string[][]> {
  const maxDepth = Math.min(options.maxDepth ?? 5, 10);
  const paths: string[][] = [];

  async function dfs(
    currentId: string,
    path: string[],
    visited: Set<string>
  ): Promise<void> {
    if (path.length > maxDepth) return;
    if (currentId === toEntityId) {
      paths.push([...path]);
      return;
    }
    if (visited.has(currentId)) return;

    visited.add(currentId);

    // Follow calls and data flow
    const outgoing = await getOutgoingRelationships(storage, currentId, {
      type: ['calls', 'produces']
    });

    for (const rel of outgoing) {
      await dfs(rel.to_id, [...path, rel.to_id], new Set(visited));
    }
  }

  await dfs(fromEntityId, [fromEntityId], new Set());

  return paths;
}

/**
 * Find common dependencies between entities
 */
export async function findCommonDependencies(
  storage: Storage,
  entityIds: string[]
): Promise<string[]> {
  if (entityIds.length === 0) return [];
  if (entityIds.length === 1) {
    const deps = await getCallees(storage, entityIds[0], 2);
    return deps.map(d => d.entityId);
  }

  // Get dependencies for each entity
  const depSets: Set<string>[] = [];

  for (const entityId of entityIds) {
    const deps = await getCallees(storage, entityId, 2);
    depSets.push(new Set(deps.map(d => d.entityId)));
  }

  // Find intersection
  let common = depSets[0];
  for (let i = 1; i < depSets.length; i++) {
    common = new Set([...common].filter(x => depSets[i].has(x)));
  }

  return [...common];
}

/**
 * Get module hierarchy for an entity
 */
export async function getModuleHierarchy(
  storage: Storage,
  entityId: string
): Promise<Entity[]> {
  const hierarchy: Entity[] = [];
  let current = await getEntityById(storage, entityId);

  while (current) {
    hierarchy.unshift(current);
    if (!current.parent_id) break;
    current = await getEntityById(storage, current.parent_id);
  }

  return hierarchy;
}

/**
 * Get all entities in a module (including nested)
 */
export async function getModuleContents(
  storage: Storage,
  moduleId: string
): Promise<Entity[]> {
  const contents: Entity[] = [];
  const directChildren = await listEntities(storage, { parent_id: moduleId });

  for (const child of directChildren) {
    contents.push(child);
    if (child.kind === 'module' || child.kind === 'class') {
      const nested = await getModuleContents(storage, child.id);
      contents.push(...nested);
    }
  }

  return contents;
}
