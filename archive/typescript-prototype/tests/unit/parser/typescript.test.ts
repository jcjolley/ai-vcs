import { describe, it, expect } from 'vitest';
import {
  parseTypeScript,
  parseTypeString,
  type ParseResult
} from '../../../src/parser/typescript.js';

describe('TypeScript Parser', () => {
  describe('parseTypeScript', () => {
    it('should parse a simple function declaration', () => {
      const source = `
function login(username: string, password: string): boolean {
  return true;
}
`;
      const result = parseTypeScript(source);

      expect(result.entities).toHaveLength(1);
      expect(result.entities[0].name).toBe('login');
      expect(result.entities[0].kind).toBe('function');
      expect(result.entities[0].signature).toBeDefined();
      expect(result.entities[0].signature!.parameters).toHaveLength(2);
      expect(result.entities[0].signature!.returnType).toBe('boolean');
    });

    it('should parse async function with Promise return', () => {
      const source = `
async function fetchUser(id: string): Promise<User> {
  return await db.find(id);
}
`;
      const result = parseTypeScript(source);

      expect(result.entities).toHaveLength(1);
      expect(result.entities[0].signature!.isAsync).toBe(true);
      expect(result.entities[0].signature!.returnType).toBe('Promise<User>');
    });

    it('should parse function with optional parameters', () => {
      const source = `
function greet(name: string, greeting?: string): string {
  return greeting ? \`\${greeting}, \${name}!\` : \`Hello, \${name}!\`;
}
`;
      const result = parseTypeScript(source);

      expect(result.entities[0].signature!.parameters).toHaveLength(2);
      expect(result.entities[0].signature!.parameters[0].optional).toBe(false);
      expect(result.entities[0].signature!.parameters[1].optional).toBe(true);
    });

    it('should parse arrow function assigned to const', () => {
      const source = `
const add = (a: number, b: number): number => a + b;
`;
      const result = parseTypeScript(source);

      expect(result.entities).toHaveLength(1);
      expect(result.entities[0].name).toBe('add');
      expect(result.entities[0].kind).toBe('function');
      expect(result.entities[0].signature!.parameters).toHaveLength(2);
    });

    it('should parse class with methods', () => {
      const source = `
class UserService {
  async findById(id: string): Promise<User> {
    return this.repo.find(id);
  }

  async create(data: CreateUserInput): Promise<User> {
    return this.repo.create(data);
  }
}
`;
      const result = parseTypeScript(source);

      // Should have class + 2 methods
      const classEntity = result.entities.find(e => e.kind === 'class');
      const methods = result.entities.filter(e => e.kind === 'method');

      expect(classEntity).toBeDefined();
      expect(classEntity!.name).toBe('UserService');
      expect(methods).toHaveLength(2);
      expect(methods.map(m => m.name).sort()).toEqual([
        'UserService.create',
        'UserService.findById'
      ]);
    });

    it('should parse interface declaration', () => {
      const source = `
interface User {
  id: string;
  name: string;
  email: string;
}
`;
      const result = parseTypeScript(source);

      expect(result.entities).toHaveLength(1);
      expect(result.entities[0].name).toBe('User');
      expect(result.entities[0].kind).toBe('type');
      expect(result.entities[0].typeDefinition).toBeDefined();
      expect(result.entities[0].typeDefinition!.kind).toBe('interface');
    });

    it('should parse type alias', () => {
      const source = `
type UserId = string;
`;
      const result = parseTypeScript(source);

      expect(result.entities).toHaveLength(1);
      expect(result.entities[0].name).toBe('UserId');
      expect(result.entities[0].kind).toBe('type');
      expect(result.entities[0].typeDefinition!.kind).toBe('type');
    });

    it('should extract throw statements', () => {
      const source = `
function validate(input: string): void {
  if (!input) {
    throw new ValidationError('Input required');
  }
  if (input.length > 100) {
    throw new LengthError('Too long');
  }
}
`;
      const result = parseTypeScript(source);

      expect(result.entities[0].signature!.throws).toContain('ValidationError');
      expect(result.entities[0].signature!.throws).toContain('LengthError');
    });

    it('should parse import statements', () => {
      const source = `
import { User, Role } from './types';
import * as utils from './utils';
import DefaultExport from './default';
`;
      const result = parseTypeScript(source);

      expect(result.imports).toHaveLength(3);

      const namedImport = result.imports.find(i => i.source === './types');
      expect(namedImport!.names).toContain('User');
      expect(namedImport!.names).toContain('Role');

      const namespaceImport = result.imports.find(i => i.source === './utils');
      expect(namespaceImport!.isNamespace).toBe(true);

      const defaultImport = result.imports.find(i => i.source === './default');
      expect(defaultImport!.isDefault).toBe(true);
    });

    it('should parse export statements', () => {
      const source = `
export function login() {}
export default class AuthService {}
export { User, Role };
`;
      const result = parseTypeScript(source);

      expect(result.exports.length).toBeGreaterThanOrEqual(2);
      expect(result.exports.some(e => e.name === 'login')).toBe(true);
      expect(result.exports.some(e => e.name === 'AuthService' && e.isDefault)).toBe(true);
    });

    it('should handle complex nested types', () => {
      const source = `
function process(data: Map<string, Array<User>>): Promise<Result<User[], Error>> {
  return Promise.resolve({ ok: true, value: [] });
}
`;
      const result = parseTypeScript(source);

      expect(result.entities[0].signature!.parameters[0].type).toBe('Map<string, Array<User>>');
      expect(result.entities[0].signature!.returnType).toBe('Promise<Result<User[], Error>>');
    });
  });

  describe('parseTypeString', () => {
    it('should parse simple types', () => {
      const result = parseTypeString('string');
      expect(result.base).toBe('string');
      expect(result.params).toEqual([]);
      expect(result.isUnion).toBe(false);
      expect(result.isIntersection).toBe(false);
    });

    it('should parse generic types', () => {
      const result = parseTypeString('Promise<User>');
      expect(result.base).toBe('Promise');
      expect(result.params).toEqual(['User']);
    });

    it('should parse multiple type parameters', () => {
      const result = parseTypeString('Map<string, number>');
      expect(result.base).toBe('Map');
      expect(result.params).toEqual(['string', 'number']);
    });

    it('should parse union types', () => {
      const result = parseTypeString('string | number | null');
      expect(result.isUnion).toBe(true);
      expect(result.params).toEqual(['string', 'number', 'null']);
    });

    it('should parse intersection types', () => {
      const result = parseTypeString('User & Admin');
      expect(result.isIntersection).toBe(true);
      expect(result.params).toEqual(['User', 'Admin']);
    });
  });
});
