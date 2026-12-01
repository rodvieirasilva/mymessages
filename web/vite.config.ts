import { execSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import { defineConfig, type Plugin } from 'vite';

function stripTestIds(code: string): string {
  // 1. Strip string-literal attributes: data-testid="..." or data-testid='...'
  let out = code.replace(/\sdata-testid=(?:"[^"]*"|'[^']*')/g, '');
  // 2. Strip brace-balanced JSX expressions: data-testid={...}
  const marker = 'data-testid={';
  let idx = out.indexOf(marker);
  while (idx !== -1) {
    let start = idx;
    while (start > 0 && (out[start - 1] === ' ' || out[start - 1] === '\t' || out[start - 1] === '\n' || out[start - 1] === '\r')) {
      start--;
    }
    let depth = 0;
    let i = idx + marker.length - 1;
    for (; i < out.length; i++) {
      if (out[i] === '{') depth++;
      else if (out[i] === '}') {
        depth--;
        if (depth === 0) { i++; break; }
      }
    }
    out = out.slice(0, start) + out.slice(i);
    idx = out.indexOf(marker, start);
  }
  return out;
}

function stripTestIdsPlugin(enabled: boolean): Plugin {
  return {
    name: 'strip-data-testid',
    enforce: 'pre',
    transform(code, id) {
      if (!enabled || !/\.(tsx|jsx)$/.test(id) || id.includes('node_modules')) return null;
      const stripped = stripTestIds(code);
      return stripped === code ? null : { code: stripped, map: null };
    },
  };
}

function getGitSha(): string {
  try {
    return execSync('git rev-parse --short HEAD', { encoding: 'utf-8' }).trim();
  } catch {
    return 'dev';
  }
}

function getAppVersion(): string {
  try {
    const pkg = JSON.parse(readFileSync('./package.json', 'utf-8'));
    return pkg.version || '0.2.0';
  } catch {
    return '0.2.0';
  }
}

const buildTime = new Date().toISOString().replace('T', ' ').slice(0, 16) + ' UTC';

export default defineConfig(({ command }) => {
  const keepTestIds = process.env.VITE_KEEP_TESTIDS === '1' || command === 'serve';
  return {
    plugins: [stripTestIdsPlugin(!keepTestIds), react(), tailwindcss()],
    define: {
      __APP_VERSION__: JSON.stringify(getAppVersion()),
      __BUILD_TIME__: JSON.stringify(buildTime),
      __GIT_SHA__: JSON.stringify(getGitSha()),
    },
    server: {
      proxy: {
        '/v1': 'http://127.0.0.1:8765',
        '/health': 'http://127.0.0.1:8765',
        '/swagger-ui': 'http://127.0.0.1:8765',
      },
    },
  };
});
