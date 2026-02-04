/**
 * MCP Server for AI-VCS
 *
 * Provides MCP tools for AI agents to interact with the version control system:
 * - aivcs_get: Get entity details
 * - aivcs_search: Semantic search for entities
 * - aivcs_whatIf: Impact analysis
 * - aivcs_commit: Commit changes
 * - aivcs_history: Get entity history
 * - aivcs_get_file: Get rendered file contents
 * - aivcs_set_file: Update file contents
 */

import { Server } from '@modelcontextprotocol/sdk/server/index.js';
import { StdioServerTransport } from '@modelcontextprotocol/sdk/server/stdio.js';
import {
  CallToolRequestSchema,
  ListToolsRequestSchema,
  type CallToolResult,
  type Tool
} from '@modelcontextprotocol/sdk/types.js';
import type { Storage } from '../storage/lance.js';
import { initStorage, closeStorage } from '../storage/lance.js';

// Import tool handlers
import { handleGet, getToolDefinition as getGetDefinition } from './tools/get.js';
import { handleSearch, getToolDefinition as getSearchDefinition } from './tools/search.js';
import { handleWhatIf, getToolDefinition as getWhatIfDefinition } from './tools/what-if.js';
import { handleCommit, getToolDefinition as getCommitDefinition } from './tools/commit.js';
import { handleHistory, getToolDefinition as getHistoryDefinition } from './tools/history.js';
import { handleGetFile, getToolDefinition as getGetFileDefinition } from './tools/get-file.js';
import { handleSetFile, getToolDefinition as getSetFileDefinition } from './tools/set-file.js';

// Server instance
let server: Server | null = null;
let storage: Storage | null = null;

/**
 * Get all tool definitions
 */
function getToolDefinitions(): Tool[] {
  return [
    getGetDefinition(),
    getSearchDefinition(),
    getWhatIfDefinition(),
    getCommitDefinition(),
    getHistoryDefinition(),
    getGetFileDefinition(),
    getSetFileDefinition()
  ];
}

/**
 * Handle tool calls
 */
async function handleToolCall(
  name: string,
  args: Record<string, unknown>
): Promise<CallToolResult> {
  if (!storage) {
    return {
      content: [{ type: 'text', text: 'Error: Storage not initialized' }],
      isError: true
    };
  }

  try {
    switch (name) {
      case 'aivcs_get':
        return await handleGet(storage, args);

      case 'aivcs_search':
        return await handleSearch(storage, args);

      case 'aivcs_whatIf':
        return await handleWhatIf(storage, args);

      case 'aivcs_commit':
        return await handleCommit(storage, args);

      case 'aivcs_history':
        return await handleHistory(storage, args);

      case 'aivcs_get_file':
        return await handleGetFile(storage, args);

      case 'aivcs_set_file':
        return await handleSetFile(storage, args);

      default:
        return {
          content: [{ type: 'text', text: `Unknown tool: ${name}` }],
          isError: true
        };
    }
  } catch (err) {
    return {
      content: [{ type: 'text', text: `Tool error: ${err}` }],
      isError: true
    };
  }
}

/**
 * Initialize and start the MCP server
 */
export async function startServer(dbPath: string): Promise<void> {
  // Initialize storage
  storage = await initStorage({ basePath: dbPath });

  // Create server
  server = new Server(
    {
      name: 'ai-vcs',
      version: '0.1.0'
    },
    {
      capabilities: {
        tools: {}
      }
    }
  );

  // Register tool list handler
  server.setRequestHandler(ListToolsRequestSchema, async () => {
    return {
      tools: getToolDefinitions()
    };
  });

  // Register tool call handler
  server.setRequestHandler(CallToolRequestSchema, async (request) => {
    const { name, arguments: args } = request.params;
    return handleToolCall(name, args as Record<string, unknown>);
  });

  // Connect to stdio transport
  const transport = new StdioServerTransport();
  await server.connect(transport);

  // Handle shutdown
  process.on('SIGINT', async () => {
    await stopServer();
    process.exit(0);
  });

  process.on('SIGTERM', async () => {
    await stopServer();
    process.exit(0);
  });
}

/**
 * Stop the MCP server
 */
export async function stopServer(): Promise<void> {
  if (server) {
    await server.close();
    server = null;
  }

  if (storage) {
    await closeStorage(storage);
    storage = null;
  }
}

/**
 * Get storage instance (for testing)
 */
export function getStorage(): Storage | null {
  return storage;
}
