#!/usr/bin/env node
/**
 * AI-VCS - AI-native Version Control System
 *
 * Entry point for the CLI application.
 */

import { run } from './cli/index.js';

run().catch(err => {
  console.error('Error:', err.message);
  process.exit(1);
});
