/**
 * Transaction exports for AI-VCS
 */

// Transaction manager
export {
  startTransaction,
  getTransactionContext,
  addADRToTransaction,
  addEntityToTransaction,
  addRelationshipToTransaction,
  transitionToSpecify,
  transitionToImplement,
  commitTransaction,
  abortTransaction,
  getTransactionStatus,
  resumeBlockedTransaction,
  type TransactionContext,
  type TransactionOptions,
  type TransactionResult
} from './manager.js';

// Commit pipeline
export {
  commit,
  quickCommit,
  batchCommit,
  type CommitInput,
  type CommitResult
} from './commit.js';

// Rollback
export {
  rollbackTransaction,
  partialRollback,
  createSavepoint,
  rollbackToSavepoint,
  type RollbackResult
} from './rollback.js';
