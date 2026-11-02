import antfu, {parserPlain} from '@antfu/eslint-config';
import htmlMultilineAttributeValue from './eslint-rules/html-multiline-attribute-value.js';

const maxLineLength = 120;

/**
 * ESLint configuration for Daystrom.
 * IntelliJ fails to resolve antfu's stylistic option type and rejects the valid `semi` setting.
 */
// noinspection JSCheckFunctionSignatures
export default antfu({
  antislop: true,
  vue: true,
  ignores: [
    'app/modules/backend/**',
    '**/generated/**',
    'stfc-mod/**',
  ],
  stylistic: {
    semi: true,
  },
}, {
  rules: {
    'antfu/reasonable-newline': 'off',
    curly: ['error', 'all'],
    'regexp/strict': 'off',
    'style/block-spacing': ['error', 'never'],
    'style/brace-style': ['error', '1tbs'],
    'style/max-len': ['warn', {code: maxLineLength}],
    'style/object-curly-spacing': ['error', 'never'],
    'style/object-property-newline': ['error', {allowAllPropertiesOnSameLine: true}],
    'style/operator-linebreak': ['error', 'after'],
    'style/quote-props': ['error', 'as-needed', {unnecessary: true}],
  },
}, {
  files: ['**/*.vue'],
  plugins: {
    html: {
      rules: {
        'multiline-attribute-value': htmlMultilineAttributeValue,
      },
    },
  },
  rules: {
    'html/multiline-attribute-value': ['warn', {indent: 2, maxLineLength}],
    'vue/first-attribute-linebreak': 'off',
    'vue/html-closing-bracket-newline': ['error', {singleline: 'never', multiline: 'never'}],
    'vue/html-indent': ['error', 2, {attribute: 2, alignAttributesVertically: false}],
    'vue/max-attributes-per-line': ['error', {singleline: 5, multiline: 5}],
    'vue/multiline-html-element-content-newline': 'warn',
    'vue/singleline-html-element-content-newline': 'warn',
  },
}, {
  // Antislop rules also target stylesheets and HTML, read them as plain text. Stylelint handles the CSS itself.
  files: ['**/*.css', '**/*.html'],
  languageOptions: {
    parser: parserPlain,
  },
}, {
  files: ['**/*.md'],
  rules: {
    'style/max-len': 'off',
  },
}, {
  files: ['**/*.json'],
  rules: {
    'style/max-len': 'off',
  },
});
