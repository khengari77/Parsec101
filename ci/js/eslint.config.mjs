// ESLint for the hand-written JavaScript (spike/, runtime/, and the app's JS glue later).
// Run from the repository root on the tracked files:
//   npx --prefix ci/js eslint -c ci/js/eslint.config.mjs $(git ls-files '*.js' '*.cjs' '*.mjs')
import js from '@eslint/js';
import globals from 'globals';

const strict = {
  ...js.configs.recommended.rules,
  'no-unused-vars': ['error', { args: 'after-used', caughtErrors: 'none' }],
  'no-var': 'error',
  'prefer-const': 'error',
  eqeqeq: ['error', 'always', { null: 'ignore' }],
  'no-shadow': 'error',
  'no-throw-literal': 'error',
  'no-promise-executor-return': 'error',
  'no-unmodified-loop-condition': 'error',
  'no-unreachable-loop': 'error',
  'no-constant-binary-expression': 'error',
  'no-self-compare': 'error',
  'no-template-curly-in-string': 'error',
  'require-atomic-updates': 'error',
  'array-callback-return': 'error',
  'consistent-return': 'error',
  'default-case-last': 'error',
  'no-fallthrough': 'error',
  'no-eval': 'error',
  'no-new-func': 'error',
  'no-return-assign': 'error',
  'no-sequences': 'error',
  'no-unused-expressions': ['error', { allowShortCircuit: true, allowTernary: true }],
  radix: 'error',
};

export default [
  {
    basePath: '../..',
    ignores: ['**/node_modules/**', 'target/**', '**/dist/**', 'ci/js/**'],
  },
  {
    basePath: '../..',
    files: ['**/*.js', '**/*.mjs'],
    languageOptions: {
      ecmaVersion: 2023,
      sourceType: 'script',
      globals: { ...globals.browser, ...globals.worker },
    },
    linterOptions: { reportUnusedDisableDirectives: 'error' },
    rules: strict,
  },
  {
    basePath: '../..',
    files: ['**/*.mjs'],
    languageOptions: { sourceType: 'module' },
  },
  {
    // The app's CodeMirror bridge is an ES module that esbuild bundles.
    basePath: '../..',
    files: ['**/ui/js/**/*.js'],
    languageOptions: { sourceType: 'module' },
  },
  {
    // The bundler script runs in Node.
    basePath: '../..',
    files: ['**/ui/js/build.mjs'],
    languageOptions: { globals: { ...globals.node } },
  },
  {
    basePath: '../..',
    files: ['**/*.cjs'],
    languageOptions: { ecmaVersion: 2023, sourceType: 'commonjs', globals: { ...globals.node } },
    linterOptions: { reportUnusedDisableDirectives: 'error' },
    rules: strict,
  },
];
