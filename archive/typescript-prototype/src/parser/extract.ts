/**
 * Data flow extraction
 *
 * Extract data flow relationships from parsed TypeScript:
 * - consumes: parameter types
 * - produces: return types
 * - throws: exception types
 * - calls: function calls
 */

import type {
  RelationshipInput,
  TypeNodeInput,
  EntityInput,
  EntityKind
} from '../types/index.js';
import type {
  ParseResult,
  ParsedEntity,
  FunctionSignature
} from './typescript.js';
import { parseTypeString } from './typescript.js';

export interface ExtractionResult {
  /** Entities to create */
  entities: EntityInput[];

  /** Types to create or reference */
  types: TypeNodeInput[];

  /** Relationships to create */
  relationships: Array<RelationshipInput & { entityName: string }>;

  /** Extracted entity data with signatures */
  parsedEntities: ParsedEntity[];
}

/**
 * Extract all data flow information from parse result
 */
export function extractDataFlow(
  parseResult: ParseResult,
  moduleName?: string
): ExtractionResult {
  const entities: EntityInput[] = [];
  const types: TypeNodeInput[] = [];
  const relationships: Array<RelationshipInput & { entityName: string }> = [];

  for (const parsed of parseResult.entities) {
    const entityName = moduleName ? `${moduleName}.${parsed.name}` : parsed.name;

    // Create entity input
    entities.push({
      name: entityName,
      kind: parsed.kind,
      source: parsed.source
    });

    // Extract data flow from function signature
    if (parsed.signature) {
      const { typesToAdd, relsToAdd } = extractSignatureDataFlow(
        entityName,
        parsed.signature
      );
      types.push(...typesToAdd);
      relationships.push(...relsToAdd);
    }

    // Extract from type definitions
    if (parsed.typeDefinition) {
      const typeId = `ts:${parsed.name}`;
      types.push({
        id: typeId,
        kind: 'defined',
        language: 'typescript'
      });

      // The entity defines this type
      relationships.push({
        entityName,
        from_id: '', // Will be filled with entity ID
        to_id: typeId,
        type: 'defines'
      });
    }
  }

  return {
    entities,
    types,
    relationships,
    parsedEntities: parseResult.entities
  };
}

/**
 * Extract data flow from a function signature
 */
function extractSignatureDataFlow(
  entityName: string,
  signature: FunctionSignature
): {
  typesToAdd: TypeNodeInput[];
  relsToAdd: Array<RelationshipInput & { entityName: string }>;
} {
  const typesToAdd: TypeNodeInput[] = [];
  const relsToAdd: Array<RelationshipInput & { entityName: string }> = [];

  // Process parameters (consumes)
  for (const param of signature.parameters) {
    const { types: paramTypes, relationships: paramRels } = processType(
      entityName,
      param.type,
      'consumes',
      {
        label: param.name,
        index: param.index,
        optional: param.optional
      }
    );
    typesToAdd.push(...paramTypes);
    relsToAdd.push(...paramRels);
  }

  // Process return type (produces)
  if (signature.returnType) {
    const { types: returnTypes, relationships: returnRels } = processType(
      entityName,
      signature.returnType,
      'produces'
    );
    typesToAdd.push(...returnTypes);
    relsToAdd.push(...returnRels);
  }

  // Process throws
  for (const throwType of signature.throws) {
    const { types: throwTypes, relationships: throwRels } = processType(
      entityName,
      throwType,
      'throws'
    );
    typesToAdd.push(...throwTypes);
    relsToAdd.push(...throwRels);
  }

  return { typesToAdd, relsToAdd };
}

/**
 * Process a type string and create type nodes + relationships
 */
function processType(
  entityName: string,
  typeStr: string,
  relationType: 'consumes' | 'produces' | 'throws',
  metadata?: Record<string, unknown>
): {
  types: TypeNodeInput[];
  relationships: Array<RelationshipInput & { entityName: string }>;
} {
  const types: TypeNodeInput[] = [];
  const relationships: Array<RelationshipInput & { entityName: string }> = [];

  const parsed = parseTypeString(typeStr);

  if (parsed.isUnion) {
    // Create union type node
    const unionId = typeStr;
    types.push({
      id: unionId,
      kind: 'union',
      language: 'typescript'
    });

    // Relationship to union type
    relationships.push({
      entityName,
      from_id: '', // Will be filled with entity ID
      to_id: unionId,
      type: relationType,
      metadata: metadata ?? {}
    });

    // Process each union member
    for (const memberType of parsed.params) {
      const memberTypes = processTypeComponent(memberType);
      types.push(...memberTypes);

      // Union type connects to its members
      relationships.push({
        entityName: '', // Type-to-type relationship
        from_id: unionId,
        to_id: memberTypes[0]?.id || memberType,
        type: 'union_of'
      });
    }
  } else if (parsed.isIntersection) {
    // Create intersection type node
    const intersectionId = typeStr;
    types.push({
      id: intersectionId,
      kind: 'intersection',
      language: 'typescript'
    });

    relationships.push({
      entityName,
      from_id: '',
      to_id: intersectionId,
      type: relationType,
      metadata: metadata ?? {}
    });

    for (const memberType of parsed.params) {
      const memberTypes = processTypeComponent(memberType);
      types.push(...memberTypes);

      relationships.push({
        entityName: '',
        from_id: intersectionId,
        to_id: memberTypes[0]?.id || memberType,
        type: 'intersection_of'
      });
    }
  } else if (parsed.params.length > 0) {
    // Parameterized type like Promise<User>
    const parameterizedId = typeStr;
    types.push({
      id: parameterizedId,
      kind: 'parameterized',
      language: 'typescript'
    });

    // Add base type
    const baseTypes = processTypeComponent(parsed.base);
    types.push(...baseTypes);

    // Relationship entity -> parameterized type
    relationships.push({
      entityName,
      from_id: '',
      to_id: parameterizedId,
      type: relationType,
      metadata: metadata ?? {}
    });

    // Parameterized type -> base type
    relationships.push({
      entityName: '',
      from_id: parameterizedId,
      to_id: parsed.base,
      type: 'generic_of'
    });

    // Process type parameters
    for (let i = 0; i < parsed.params.length; i++) {
      const paramTypes = processTypeComponent(parsed.params[i]);
      types.push(...paramTypes);

      relationships.push({
        entityName: '',
        from_id: parameterizedId,
        to_id: paramTypes[0]?.id || parsed.params[i],
        type: 'type_param',
        metadata: { index: i }
      });
    }
  } else {
    // Simple type
    const simpleTypes = processTypeComponent(parsed.base);
    types.push(...simpleTypes);

    relationships.push({
      entityName,
      from_id: '',
      to_id: simpleTypes[0]?.id || parsed.base,
      type: relationType,
      metadata: metadata ?? {}
    });
  }

  return { types, relationships };
}

/**
 * Process a single type component (not union/intersection/parameterized)
 */
function processTypeComponent(typeStr: string): TypeNodeInput[] {
  const trimmed = typeStr.trim();

  // Check for primitives
  const primitives = ['string', 'number', 'boolean', 'void', 'null', 'undefined', 'any', 'unknown', 'never'];
  const lowerType = trimmed.toLowerCase();

  if (primitives.includes(lowerType)) {
    // Capitalize primitive for consistency
    const primitiveId = lowerType.charAt(0).toUpperCase() + lowerType.slice(1);
    return [{
      id: primitiveId,
      kind: 'primitive',
      language: null
    }];
  }

  // Check for array shorthand
  if (trimmed.endsWith('[]')) {
    const elementType = trimmed.slice(0, -2);
    const elementTypes = processTypeComponent(elementType);

    return [
      {
        id: trimmed,
        kind: 'parameterized',
        language: 'typescript'
      },
      ...elementTypes
    ];
  }

  // Check for parameterized types
  const parsed = parseTypeString(trimmed);
  if (parsed.params.length > 0) {
    const results: TypeNodeInput[] = [{
      id: trimmed,
      kind: 'parameterized',
      language: 'typescript'
    }];

    // Add base type
    results.push({
      id: parsed.base,
      kind: 'external', // Assume external for now
      language: 'typescript'
    });

    // Add parameter types
    for (const param of parsed.params) {
      results.push(...processTypeComponent(param));
    }

    return results;
  }

  // Defined type (interface, class, type alias)
  // Use ts: prefix for TypeScript defined types
  return [{
    id: `ts:${trimmed}`,
    kind: 'defined',
    language: 'typescript'
  }];
}

/**
 * Extract function calls from source code
 * Returns pairs of (caller entity name, callee function name)
 */
export function extractCalls(
  source: string,
  entityName: string
): { callee: string }[] {
  const calls: { callee: string }[] = [];

  // Simple regex-based extraction for MVP
  // More sophisticated extraction would use tree-sitter call_expression nodes
  const callPattern = /\b([a-zA-Z_][a-zA-Z0-9_]*)\s*\(/g;
  let match;

  while ((match = callPattern.exec(source)) !== null) {
    const callee = match[1];
    // Filter out common false positives
    const ignore = ['if', 'for', 'while', 'switch', 'catch', 'function', 'return', 'throw', 'new'];
    if (!ignore.includes(callee)) {
      calls.push({ callee });
    }
  }

  return calls;
}

/**
 * Combine extraction results from multiple files
 */
export function mergeExtractionResults(
  results: ExtractionResult[]
): ExtractionResult {
  const entities: EntityInput[] = [];
  const types: TypeNodeInput[] = [];
  const relationships: Array<RelationshipInput & { entityName: string }> = [];
  const parsedEntities: ParsedEntity[] = [];

  // Use Set to deduplicate type IDs
  const seenTypeIds = new Set<string>();

  for (const result of results) {
    entities.push(...result.entities);
    parsedEntities.push(...result.parsedEntities);
    relationships.push(...result.relationships);

    for (const type of result.types) {
      if (!seenTypeIds.has(type.id)) {
        seenTypeIds.add(type.id);
        types.push(type);
      }
    }
  }

  return { entities, types, relationships, parsedEntities };
}
