/**
 * MCP Server exports for AI-VCS
 */

export {
  startServer,
  stopServer,
  getStorage
} from './server.js';

// Re-export tool handlers for testing
export { handleGet } from './tools/get.js';
export { handleSearch } from './tools/search.js';
export { handleWhatIf } from './tools/what-if.js';
export { handleCommit } from './tools/commit.js';
export { handleHistory } from './tools/history.js';
export { handleGetFile } from './tools/get-file.js';
export { handleSetFile } from './tools/set-file.js';
