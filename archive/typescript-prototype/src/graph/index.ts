/**
 * Graph engine exports for AI-VCS
 */

// Graph engine
export {
  getEntityWithContext,
  getEntityDataFlow,
  getCallers,
  getCallees,
  getTests,
  getTypeConsumers,
  getTypeProducers,
  traverse,
  findTypeUsages,
  traceDataFlow,
  findCommonDependencies,
  getModuleHierarchy,
  getModuleContents,
  type TraversalOptions,
  type TraversalResult,
  type DataFlowEdge,
  type EntityDataFlow
} from './engine.js';

// Impact analysis
export {
  whatIf,
  type ContractChange,
  type AffectedEntity,
  type TestImplication,
  type BreakingChange,
  type WhatIfResult,
  type WhatIfOptions
} from './impact.js';
