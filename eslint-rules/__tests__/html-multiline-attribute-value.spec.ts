import {Linter} from 'eslint';
import {describe, expect, it} from 'vitest';
import vueParser from 'vue-eslint-parser';
import rule from '../html-multiline-attribute-value.ts';

/**
 * Options used by the local rule formatting test helper.
 */
interface FormatOptions {
  filename?: string;
  maxLineLength?: number;
}

/**
 * Runs the multiline attribute rule with autofixing enabled.
 *
 * @param source - HTML or Vue template source to verify.
 * @param options - Optional filename and maximum line length.
 * @param options.filename - Parser filename used to select HTML or Vue handling.
 * @param options.maxLineLength - Preferred maximum source line length.
 * @returns ESLint verification and autofix result.
 */
function format(
  source: string,
  {filename = 'template.html', maxLineLength = 120}: FormatOptions = {},
) {
  const linter = new Linter();
  const config: Linter.Config = {
    files: ['**/*.{html,vue}'],
    languageOptions: {
      parser: vueParser,
    },
    plugins: {
      html: {
        rules: {
          'multiline-attribute-value': rule,
        },
      },
    },
    rules: {
      'html/multiline-attribute-value': ['warn', {indent: 2, maxLineLength}],
    },
  };
  return linter.verifyAndFix(source, config, {filename});
}

describe('html-multiline-attribute-value', () => {
  it('leaves JavaScript-compatible TypeScript source untouched without template parser services', () => {
    const source = `const markup = '<div class="alpha beta gamma delta epsilon"></div>';`;
    const linter = new Linter();
    const result = linter.verifyAndFix(source, {
      files: ['**/*.ts'],
      plugins: {html: {rules: {'multiline-attribute-value': rule}}},
      rules: {'html/multiline-attribute-value': 'warn'},
    }, {filename: 'module.ts'});

    expect(result.fixed).toBe(false);
    expect(result.output).toBe(source);
    expect(result.messages).toHaveLength(0);
  });

  it.each([':http-equiv="policy"', 'http-equiv'])(
    'treats meta content with %s as regular text rather than a static CSP declaration',
    (attribute) => {
      const source = `<meta ${attribute} content="alpha beta gamma delta epsilon">`;
      const result = format(source, {maxLineLength: 32});

      expect(result.fixed).toBe(true);
      expect(result.output).toBe([
        `<meta ${attribute}`,
        '  content="alpha beta gamma',
        '    delta epsilon">',
      ].join('\n'));
      expect(result.messages).toHaveLength(0);
    },
  );

  it('keeps a Vue-bound http-equiv directive and wraps its content as regular text', () => {
    const source = [
      '<template>',
      '  <meta :http-equiv="policy" content="alpha beta gamma delta epsilon">',
      '</template>',
    ].join('\n');
    const result = format(source, {filename: 'Component.vue', maxLineLength: 32});

    expect(result.fixed).toBe(true);
    expect(result.output).toBe([
      '<template>',
      '  <meta :http-equiv="policy"',
      '    content="alpha beta gamma',
      '      delta epsilon">',
      '</template>',
    ].join('\n'));
    expect(result.messages).toHaveLength(0);
  });

  it('leaves short static, directive, and boolean attributes untouched', () => {
    const source = '<input class="field" :aria-label="label" disabled>';
    const result = format(source);

    expect(result.fixed).toBe(false);
    expect(result.output).toBe(source);
    expect(result.messages).toHaveLength(0);
  });

  it('does not rewrite character references from long static attributes', () => {
    const source = '<div title="Tom &amp; Jerry and some more words here to force a line wrap"></div>';
    const result = format(source, {maxLineLength: 40});

    expect(result.fixed).toBe(false);
    expect(result.output).toBe(source);
    expect(result.messages).toHaveLength(0);
  });

  it('does not rewrite inline styles containing double quotes', () => {
    const source = '<p style=\'content: "x"; color: red\'>Text</p>';
    const result = format(source);

    expect(result.fixed).toBe(false);
    expect(result.output).toBe(source);
    expect(result.messages).toHaveLength(0);
  });

  it('wraps long static attributes and moves trailing attributes to their own line', () => {
    const result = format(
      '<div class="alpha beta gamma delta epsilon" id="target"></div>',
      {maxLineLength: 32},
    );

    expect(result.fixed).toBe(true);
    expect(result.output).toBe([
      '<div',
      '  class="alpha beta gamma delta',
      '    epsilon"',
      '  id="target"></div>',
    ].join('\n'));
    expect(result.messages).toHaveLength(0);
  });

  it('accepts an already formatted multiline static attribute', () => {
    const source = [
      '<div',
      '  class="alpha beta gamma delta',
      '    epsilon"',
      '  id="target"></div>',
    ].join('\n');
    const result = format(source, {maxLineLength: 32});

    expect(result.fixed).toBe(false);
    expect(result.output).toBe(source);
    expect(result.messages).toHaveLength(0);
  });

  it('normalizes a multiline empty static attribute', () => {
    const result = format('<div\n  class="\n">\n</div>');

    expect(result.fixed).toBe(true);
    expect(result.output).toBe('<div\n  class="">\n</div>');
    expect(result.messages).toHaveLength(0);
  });

  it('uses the Vue template visitor while ignoring directives and boolean attributes', () => {
    const source = '<template><input :aria-label="label" disabled></template>';
    const result = format(source, {filename: 'Component.vue'});

    expect(result.fixed).toBe(false);
    expect(result.output).toBe(source);
    expect(result.messages).toHaveLength(0);
  });

  it('treats content attributes outside CSP meta elements as regular token lists', () => {
    const result = format(
      '<div content="alpha beta gamma delta epsilon"></div>',
      {maxLineLength: 28},
    );

    expect(result.fixed).toBe(true);
    expect(result.output).toBe([
      '<div',
      '  content="alpha beta gamma',
      '    delta epsilon"></div>',
    ].join('\n'));
    expect(result.messages).toHaveLength(0);
  });

  it('keeps content security policy directives together while wrapping', () => {
    const source = [
      '<meta',
      '  http-equiv="Content-Security-Policy"',
      '  content="default-src  \'self\'; img-src data: https:; script-src \'none\'">',
    ].join('\n');
    const result = format(source, {maxLineLength: 50});

    expect(result.fixed).toBe(true);
    expect(result.output).toBe([
      '<meta',
      '  http-equiv="Content-Security-Policy"',
      '  content="default-src \'self\';',
      '    img-src data: https:; script-src \'none\';">',
    ].join('\n'));
    expect(result.messages).toHaveLength(0);
  });

  it('normalizes compact inline styles', () => {
    const result = format('<p style="margin:0;font-size:15px;">Text</p>');

    expect(result.fixed).toBe(true);
    expect(result.output).toBe('<p style="margin: 0; font-size: 15px;">Text</p>');
  });

  it('wraps styles between declarations', () => {
    const source = [
      '<body',
      '  style="margin: 0; padding: 24px; background-color: #ffffff; font-family: Arial, Helvetica, sans-serif;',
      '    font-size: 15px; line-height: 1.5; color: #333333;">',
    ].join('\n');
    const result = format(source);

    expect(result.fixed).toBe(false);
    expect(result.messages).toHaveLength(0);
  });

  it('preserves semicolons inside CSS values', () => {
    const source = `<p style="content:'a;b';background-image:` +
      `url('data:image/svg+xml;charset=utf-8,%3Csvg%2F%3E');">Text</p>`;
    const result = format(source);

    expect(result.output).toContain('content: \'a;b\';');
    expect(result.output).toContain(
      'background-image: url(\'data:image/svg+xml;charset=utf-8,%3Csvg%2F%3E\');',
    );
  });

  it('preserves escaped quotes and semicolons inside unquoted functions', () => {
    const source = '<p style="content:\'a\\\';b\';' +
      'background-image:url(data:image/svg+xml;charset=utf-8,%3Csvg%2F%3E);color:red">Text</p>';
    const result = format(source);

    expect(result.output).toContain('content: \'a\\\';b\';');
    expect(result.output).toContain(
      'background-image: url(data:image/svg+xml;charset=utf-8,%3Csvg%2F%3E);',
    );
    expect(result.output).toContain('color: red');
  });

  it('normalizes whitespace around quoted style fragments', () => {
    const result = format(
      '<p style="font-family:Arial,   \'Helvetica Neue\', sans-serif; color:  red;">Text</p>',
    );

    expect(result.output).toContain('font-family: Arial, \'Helvetica Neue\', sans-serif;');
    expect(result.output).toContain('color: red;');
  });
});
