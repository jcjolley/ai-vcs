/**
 * Storage layer exports for AI-VCS
 */

// LanceDB connection
export {
  type StorageConfig,
  type Storage,
  initStorage,
  closeStorage,
  getStorageVersion,
  isStorageInitialized
} from './lance.js';

// Entity operations
export {
  createEntity,
  getEntityById,
  getEntityByName,
  updateEntity,
  deleteEntity,
  listEntities,
  searchEntities,
  updateEntityEmbedding,
  transitionEntityState,
  entityNameExists
} from './entities.js';

// Type operations
export {
  createTypeNode,
  getTypeNodeById,
  getOrCreateTypeNode,
  updateTypeNode,
  deleteTypeNode,
  listTypeNodes,
  getTypesByEntity,
  ensurePrimitiveTypes,
  resolveType,
  searchTypes
} from './types.js';

// Relationship operations
export {
  createRelationship,
  getRelationship,
  updateRelationshipMetadata,
  deleteRelationship,
  getOutgoingRelationships,
  getIncomingRelationships,
  deleteEntityRelationships,
  getTypeConsumers,
  getTypeProducers,
  getCallers,
  getCallees,
  getTests,
  listRelationships,
  createRelationships,
  replaceOutgoingRelationships
} from './relationships.js';

// ADR operations
export {
  createADR,
  getADRById,
  getADRsByEntity,
  getADRsByChain,
  getLatestADR,
  deleteADR,
  deleteEntityADRs,
  deleteChainADRs,
  listADRs,
  getAcceptanceCriteria,
  searchADRs
} from './adrs.js';

// Chain operations
export {
  createChain,
  getChainById,
  updateChain,
  transitionChainPhase,
  addEntityToChain,
  addTypeToChain,
  setChainADR,
  commitChain,
  abandonChain,
  deleteChain,
  listChains,
  getActiveChains,
  getChainsForEntity,
  checkChainConflicts
} from './chains.js';
