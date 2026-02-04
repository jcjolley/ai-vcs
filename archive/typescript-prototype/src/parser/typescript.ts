/**
 * TypeScript parser using tree-sitter
 *
 * Extracts semantic information from TypeScript source code:
 * - Function signatures (parameters, return types, throws)
 * - Class definitions and methods
 * - Type declarations
 * - Import/export relationships
 */

import Parser from 'tree-sitter';
import TypeScript from 'tree-sitter-typescript';
import type { EntityKind } from '../types/index.js';

// Initialize parser
const parser = new Parser();
parser.setLanguage(TypeScript.typescript);

export interface ParsedEntity {
  name: string;
  kind: EntityKind;
  startLine: number;
  endLine: number;
  source: string;
  signature?: FunctionSignature;
  typeDefinition?: TypeDefinition;
  children?: ParsedEntity[];
}

export interface FunctionSignature {
  parameters: ParameterInfo[];
  returnType: string | null;
  isAsync: boolean;
  throws: string[];
}

export interface ParameterInfo {
  name: string;
  type: string;
  optional: boolean;
  index: number;
}

export interface TypeDefinition {
  name: string;
  kind: 'interface' | 'type' | 'class' | 'enum';
  source: string;
}

export interface ParseResult {
  entities: ParsedEntity[];
  imports: ImportInfo[];
  exports: ExportInfo[];
}

export interface ImportInfo {
  source: string;
  names: string[];
  isDefault: boolean;
  isNamespace: boolean;
}

export interface ExportInfo {
  name: string;
  isDefault: boolean;
}

/**
 * Parse TypeScript source code and extract entities
 */
export function parseTypeScript(source: string): ParseResult {
  const tree = parser.parse(source);
  const entities: ParsedEntity[] = [];
  const imports: ImportInfo[] = [];
  const exports: ExportInfo[] = [];

  // Walk the AST
  walkNode(tree.rootNode, source, entities, imports, exports);

  return { entities, imports, exports };
}

/**
 * Get raw syntax tree (for debugging/advanced use)
 */
export function getSyntaxTree(source: string): Parser.Tree {
  return parser.parse(source);
}

/**
 * Walk AST node and extract entities
 */
function walkNode(
  node: Parser.SyntaxNode,
  source: string,
  entities: ParsedEntity[],
  imports: ImportInfo[],
  exports: ExportInfo[],
  parentName?: string
): void {
  switch (node.type) {
    case 'function_declaration':
    case 'arrow_function':
    case 'function_expression':
      extractFunction(node, source, entities, parentName);
      break;

    case 'class_declaration':
      extractClass(node, source, entities);
      return; // Don't recurse into class body - extractClass handles methods

    case 'interface_declaration':
    case 'type_alias_declaration':
      extractTypeDeclaration(node, source, entities);
      break;

    case 'import_statement':
      extractImport(node, imports);
      break;

    case 'export_statement':
      extractExport(node, exports);
      break;

    case 'method_definition':
      extractMethod(node, source, entities, parentName);
      break;

    case 'lexical_declaration':
    case 'variable_declaration':
      // Check if it's a function assigned to a variable
      extractVariableFunction(node, source, entities, parentName);
      break;
  }

  // Recurse into children
  for (const child of node.children) {
    walkNode(child, source, entities, imports, exports, parentName);
  }
}

/**
 * Extract function declaration
 */
function extractFunction(
  node: Parser.SyntaxNode,
  source: string,
  entities: ParsedEntity[],
  parentName?: string
): void {
  const nameNode = node.childForFieldName('name');
  if (!nameNode) return;

  const name = parentName ? `${parentName}.${nameNode.text}` : nameNode.text;
  const signature = extractFunctionSignature(node, source);

  entities.push({
    name,
    kind: 'function',
    startLine: node.startPosition.row + 1,
    endLine: node.endPosition.row + 1,
    source: node.text,
    signature
  });
}

/**
 * Extract method from class
 */
function extractMethod(
  node: Parser.SyntaxNode,
  source: string,
  entities: ParsedEntity[],
  parentName?: string
): void {
  const nameNode = node.childForFieldName('name');
  if (!nameNode) return;

  const name = parentName ? `${parentName}.${nameNode.text}` : nameNode.text;
  const signature = extractFunctionSignature(node, source);

  entities.push({
    name,
    kind: 'method',
    startLine: node.startPosition.row + 1,
    endLine: node.endPosition.row + 1,
    source: node.text,
    signature
  });
}

/**
 * Extract function signature (parameters, return type, async, throws)
 */
function extractFunctionSignature(
  node: Parser.SyntaxNode,
  source: string
): FunctionSignature {
  const parameters: ParameterInfo[] = [];
  let returnType: string | null = null;
  let isAsync = false;
  const throws: string[] = [];

  // Check for async keyword
  isAsync = source.slice(node.startIndex, node.startIndex + 50).includes('async');

  // Extract parameters
  const paramsNode = node.childForFieldName('parameters');
  if (paramsNode) {
    let index = 0;
    for (const child of paramsNode.children) {
      if (child.type === 'required_parameter' || child.type === 'optional_parameter') {
        const paramName = child.childForFieldName('pattern')?.text ||
                         child.childForFieldName('name')?.text || '';
        const typeNode = child.childForFieldName('type');
        const paramType = typeNode ? typeNode.text.replace(/^:\s*/, '') : 'any';
        const optional = child.type === 'optional_parameter' ||
                        child.text.includes('?');

        if (paramName) {
          parameters.push({
            name: paramName,
            type: paramType,
            optional,
            index: index++
          });
        }
      }
    }
  }

  // Extract return type
  const returnTypeNode = node.childForFieldName('return_type');
  if (returnTypeNode) {
    returnType = returnTypeNode.text.replace(/^:\s*/, '');
  }

  // Extract throw statements (basic extraction)
  const throwNodes = findNodes(node, 'throw_statement');
  for (const throwNode of throwNodes) {
    const throwExpr = throwNode.children[1];
    if (throwExpr) {
      // Try to extract the error type
      if (throwExpr.type === 'new_expression') {
        const constructorName = throwExpr.childForFieldName('constructor')?.text;
        if (constructorName && !throws.includes(constructorName)) {
          throws.push(constructorName);
        }
      }
    }
  }

  return { parameters, returnType, isAsync, throws };
}

/**
 * Extract class declaration with methods
 */
function extractClass(
  node: Parser.SyntaxNode,
  source: string,
  entities: ParsedEntity[]
): void {
  const nameNode = node.childForFieldName('name');
  if (!nameNode) return;

  const className = nameNode.text;
  const children: ParsedEntity[] = [];

  // Find class body and extract methods
  const bodyNode = node.childForFieldName('body');
  if (bodyNode) {
    for (const child of bodyNode.children) {
      if (child.type === 'method_definition' ||
          child.type === 'public_field_definition') {
        const methodName = child.childForFieldName('name')?.text;
        if (methodName) {
          const signature = child.type === 'method_definition'
            ? extractFunctionSignature(child, source)
            : undefined;

          children.push({
            name: `${className}.${methodName}`,
            kind: 'method',
            startLine: child.startPosition.row + 1,
            endLine: child.endPosition.row + 1,
            source: child.text,
            signature
          });
        }
      }
    }
  }

  entities.push({
    name: className,
    kind: 'class',
    startLine: node.startPosition.row + 1,
    endLine: node.endPosition.row + 1,
    source: node.text,
    children
  });

  // Also add methods as top-level entities
  entities.push(...children);
}

/**
 * Extract type declaration (interface or type alias)
 */
function extractTypeDeclaration(
  node: Parser.SyntaxNode,
  source: string,
  entities: ParsedEntity[]
): void {
  const nameNode = node.childForFieldName('name');
  if (!nameNode) return;

  const typeName = nameNode.text;
  const kind = node.type === 'interface_declaration' ? 'interface' : 'type';

  entities.push({
    name: typeName,
    kind: 'type',
    startLine: node.startPosition.row + 1,
    endLine: node.endPosition.row + 1,
    source: node.text,
    typeDefinition: {
      name: typeName,
      kind: kind as 'interface' | 'type',
      source: node.text
    }
  });
}

/**
 * Extract import statement
 */
function extractImport(
  node: Parser.SyntaxNode,
  imports: ImportInfo[]
): void {
  const sourceNode = node.childForFieldName('source');
  if (!sourceNode) return;

  const source = sourceNode.text.replace(/['"]/g, '');
  const names: string[] = [];
  let isDefault = false;
  let isNamespace = false;

  // Check for different import patterns
  for (const child of node.children) {
    if (child.type === 'import_clause') {
      for (const clauseChild of child.children) {
        if (clauseChild.type === 'identifier') {
          // Default import
          names.push(clauseChild.text);
          isDefault = true;
        } else if (clauseChild.type === 'named_imports') {
          // Named imports
          for (const namedChild of clauseChild.children) {
            if (namedChild.type === 'import_specifier') {
              const nameNode = namedChild.childForFieldName('name');
              if (nameNode) {
                names.push(nameNode.text);
              }
            }
          }
        } else if (clauseChild.type === 'namespace_import') {
          // Namespace import: import * as X from '...'
          isNamespace = true;
          const aliasNode = clauseChild.childForFieldName('alias');
          if (aliasNode) {
            names.push(aliasNode.text);
          }
        }
      }
    }
  }

  if (names.length > 0 || source) {
    imports.push({ source, names, isDefault, isNamespace });
  }
}

/**
 * Extract export statement
 */
function extractExport(
  node: Parser.SyntaxNode,
  exports: ExportInfo[]
): void {
  // Check for default export
  const hasDefault = node.children.some(c => c.type === 'default');

  // Check for named exports
  for (const child of node.children) {
    if (child.type === 'function_declaration' ||
        child.type === 'class_declaration' ||
        child.type === 'interface_declaration' ||
        child.type === 'type_alias_declaration') {
      const nameNode = child.childForFieldName('name');
      if (nameNode) {
        exports.push({ name: nameNode.text, isDefault: hasDefault });
      }
    } else if (child.type === 'export_clause') {
      for (const specifier of child.children) {
        if (specifier.type === 'export_specifier') {
          const nameNode = specifier.childForFieldName('name');
          if (nameNode) {
            exports.push({ name: nameNode.text, isDefault: false });
          }
        }
      }
    }
  }
}

/**
 * Extract functions assigned to variables (const foo = () => {})
 */
function extractVariableFunction(
  node: Parser.SyntaxNode,
  source: string,
  entities: ParsedEntity[],
  parentName?: string
): void {
  for (const child of node.children) {
    if (child.type === 'variable_declarator') {
      const nameNode = child.childForFieldName('name');
      const valueNode = child.childForFieldName('value');

      if (nameNode && valueNode &&
          (valueNode.type === 'arrow_function' || valueNode.type === 'function_expression')) {
        const name = parentName ? `${parentName}.${nameNode.text}` : nameNode.text;
        const signature = extractFunctionSignature(valueNode, source);

        entities.push({
          name,
          kind: 'function',
          startLine: node.startPosition.row + 1,
          endLine: node.endPosition.row + 1,
          source: node.text,
          signature
        });
      }
    }
  }
}

/**
 * Find all nodes of a given type in the tree
 */
function findNodes(node: Parser.SyntaxNode, type: string): Parser.SyntaxNode[] {
  const results: Parser.SyntaxNode[] = [];

  function walk(n: Parser.SyntaxNode): void {
    if (n.type === type) {
      results.push(n);
    }
    for (const child of n.children) {
      walk(child);
    }
  }

  walk(node);
  return results;
}

/**
 * Parse a type string and extract component types
 * e.g., "Promise<User>" -> { base: "Promise", params: ["User"] }
 */
export function parseTypeString(typeStr: string): {
  base: string;
  params: string[];
  isUnion: boolean;
  isIntersection: boolean;
} {
  const trimmed = typeStr.trim();

  // Check for union types
  if (trimmed.includes(' | ')) {
    return {
      base: trimmed,
      params: trimmed.split(' | ').map(t => t.trim()),
      isUnion: true,
      isIntersection: false
    };
  }

  // Check for intersection types
  if (trimmed.includes(' & ')) {
    return {
      base: trimmed,
      params: trimmed.split(' & ').map(t => t.trim()),
      isUnion: false,
      isIntersection: true
    };
  }

  // Check for generic types
  const genericMatch = trimmed.match(/^([^<]+)<(.+)>$/);
  if (genericMatch) {
    const base = genericMatch[1];
    // Simple param extraction (doesn't handle nested generics perfectly)
    const paramsStr = genericMatch[2];
    const params = paramsStr.split(',').map(p => p.trim());

    return {
      base,
      params,
      isUnion: false,
      isIntersection: false
    };
  }

  return {
    base: trimmed,
    params: [],
    isUnion: false,
    isIntersection: false
  };
}
