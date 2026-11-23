import type {Rule, SourceCode} from 'eslint';
import type {AST, parseForESLint} from 'vue-eslint-parser';

/**
 * Options accepted by the multiline attribute value rule.
 */
interface RuleOptions {
  indent?: number;
  maxLineLength?: number;
}

/**
 * A parsed inline style declaration together with its original terminator state.
 */
interface StyleDeclaration {
  content: string;
  /** Whether the declaration ended with a semicolon in the source attribute. */
  terminated: boolean;
}

/**
 * Attribute node types emitted by vue-eslint-parser for HTML and Vue templates.
 */
type TemplateAttribute = AST.VAttribute | AST.VDirective;

/**
 * Parser services supplied by vue-eslint-parser for template and HTML visitors.
 */
type VueParserServices = NonNullable<ReturnType<typeof parseForESLint>['services']>;

/**
 * Quote and escape state shared by the inline CSS scanners.
 */
interface QuotedTextState {
  quote: string;
  escaped: boolean;
}

/** ESLint rule that normalizes and wraps static HTML and Vue attribute values. */
const rule: Rule.RuleModule = {
  meta: {
    type: 'layout',
    fixable: 'whitespace',
    docs: {
      description: 'Normalize and consistently wrap static HTML attribute values, CSP directives, and inline styles.',
    },
    schema: [{
      type: 'object',
      properties: {
        indent: {
          type: 'integer',
          minimum: 0,
        },
        maxLineLength: {
          type: 'integer',
          minimum: 1,
        },
      },
      additionalProperties: false,
    }],
    messages: {
      attributeFormat: 'Static attribute values must be consistently wrapped.',
    },
  },
  /**
   * Creates the visitor used to validate and fix template attributes.
   *
   * @param context - ESLint rule execution context.
   * @returns Rule listener for Vue templates and standalone HTML documents.
   */
  create(context) {
    const sourceCode = context.sourceCode;
    const [{indent = 2, maxLineLength = 120} = {}] = context.options as [RuleOptions?];

    /**
     * Normalizes and wraps one literal static attribute.
     *
     * @param node - Static attribute node to inspect.
     */
    function checkStaticAttribute(node: AST.VAttribute): void {
      if (!node.value) {
        return;
      }

      const name = node.key.name;
      const prefix = linePrefix(sourceCode, node.range[0], node.loc.start);
      const suffix = lineSuffix(sourceCode, node.loc.end);
      const startsOwnLine = prefix.trim() === '';
      const cspContent = isContentSecurityPolicyContent(node);
      const styleAttribute = attributeName(node) === 'style';
      // Regular attributes wrap on whitespace, CSP values wrap between directives, and inline styles wrap between
      // declarations so semantic units are never split across lines.
      let tokens = normalizeAttributeValue(node.value.value);
      if (cspContent) {
        tokens = normalizeCspDirectives(node.value.value);
      } else if (styleAttribute) {
        tokens = normalizeStyleDeclarations(node.value.value);
      }

      const compactContent = tokens.join(' ');
      const compactAttribute = `${name}="${compactContent}"`;
      const currentAttribute = sourceCode.text.slice(node.range[0], node.range[1]);
      // vue-eslint-parser decodes character references, while the fixer always emits double-quoted attributes.
      // Rewriting either case could corrupt the source, so leave the original attribute untouched.
      if (compactContent.includes('"') || currentAttribute.includes('&')) {
        return;
      }

      const isMultiline = currentAttribute.includes('\n');
      const needsWrapping = isMultiline || node.loc.start.column + compactAttribute.length > maxLineLength;
      const needsStyleNormalization = styleAttribute && currentAttribute !== compactAttribute;

      if (!needsWrapping && !needsStyleNormalization) {
        return;
      }

      // Preserve the current column for standalone attributes. Inline attributes are moved below the start tag and
      // therefore use the tag column plus the configured indentation.
      const baseIndent = startsOwnLine ?
        node.loc.start.column :
        node.parent.loc.start.column + indent;
      const continuationIndent = baseIndent + indent;
      const formattedAttribute = formatAttribute(name, tokens, baseIndent, continuationIndent, maxLineLength);

      if (!needsWrapping) {
        context.report({
          loc: node.loc,
          messageId: 'attributeFormat',
          fix(fixer) {
            return fixer.replaceTextRange(node.range, formattedAttribute);
          },
        });
        return;
      }

      if (currentAttribute === formattedAttribute && startsOwnLine && isAllowedSuffix(suffix)) {
        return;
      }

      context.report({
        loc: node.loc,
        messageId: 'attributeFormat',
        fix(fixer) {
          const start = startsOwnLine ?
            node.range[0] :
              previousInlineWhitespaceStart(sourceCode.text, node.range[0]);
          const prefixReplacement = startsOwnLine ? '' : `\n${spaces(baseIndent)}`;
          const suffixWhitespace = suffix.match(/^[ \t]*/u)![0];
          const hasTrailingAttribute = !isAllowedSuffix(suffix);
          const end = hasTrailingAttribute ?
            node.range[1] + suffixWhitespace.length :
            node.range[1];
          const suffixReplacement = hasTrailingAttribute ? `\n${spaces(baseIndent)}` : '';

          return fixer.replaceTextRange(
            [start, end],
            `${prefixReplacement}${formattedAttribute}${suffixReplacement}`,
          );
        },
      });
    }

    /**
     * Routes supported parser attributes to the static attribute formatter.
     *
     * @param node - Attribute or directive node emitted by vue-eslint-parser.
     */
    function checkAttribute(node: TemplateAttribute): void {
      if (node.directive) {
        return;
      }

      checkStaticAttribute(node);
    }

    const templateVisitor = {
      VAttribute: checkAttribute,
    };

    const parserServices = sourceCode.parserServices as Partial<VueParserServices>;
    const program = sourceCode.ast;
    if ('templateBody' in program && program.templateBody && parserServices.defineTemplateBodyVisitor) {
      return parserServices.defineTemplateBodyVisitor(templateVisitor) as Rule.RuleListener;
    }

    if (parserServices.defineDocumentVisitor) {
      return parserServices.defineDocumentVisitor(templateVisitor) as Rule.RuleListener;
    }

    // Template nodes can only be traversed through vue-eslint-parser services.
    return {};
  },
};

// ---- Source text helpers ----

/**
 * Returns the text before a node on its source line.
 *
 * @param sourceCode - ESLint source representation.
 * @param index - Absolute start index of the node.
 * @param line - Source location of the node start.
 * @returns Text between the line start and the node.
 */
function linePrefix(sourceCode: SourceCode, index: number, line: AST.Location): string {
  return sourceCode.text.slice(index - line.column, index);
}

/**
 * Returns the text after a node on its source line.
 *
 * @param sourceCode - ESLint source representation.
 * @param line - Source location of the node end.
 * @returns Text between the node and the line end.
 */
function lineSuffix(sourceCode: SourceCode, line: AST.Location): string {
  const lineText = sourceCode.lines[line.line - 1]!;
  return lineText.slice(line.column);
}

/**
 * Checks whether an attribute may remain directly before the closing bracket of its start tag.
 *
 * @param suffix - Source text following the attribute.
 * @returns Whether the suffix contains no trailing attribute.
 */
function isAllowedSuffix(suffix: string): boolean {
  const trimmed = suffix.trimStart();
  return trimmed === '' || trimmed.startsWith('>') || trimmed.startsWith('/>');
}

/**
 * Creates an indentation string.
 *
 * @param count - Number of spaces to create.
 * @returns A string containing the requested number of spaces.
 */
// eslint-disable-next-line slop/no-trivial-functions -- Keeps the shared indentation operation named.
function spaces(count: number): string {
  return ' '.repeat(count);
}

/**
 * Finds the start of the horizontal whitespace immediately preceding a node.
 *
 * @param text - Complete source text.
 * @param index - Absolute start index of the node.
 * @returns Index of the first preceding space or tab.
 */
function previousInlineWhitespaceStart(text: string, index: number): number {
  let start = index;
  while (start > 0 && /[ \t]/u.test(text[start - 1]!)) {
    start -= 1;
  }

  return start;
}

// ---- Attribute inspection ----

/**
 * Resolves a lowercase static attribute name when available.
 *
 * @param node - Attribute or directive node.
 * @returns Lowercase attribute name, or an empty string for non-static names.
 */
function attributeName(node: TemplateAttribute): string {
  return typeof node.key.name === 'string' ? node.key.name.toLowerCase() : '';
}

/**
 * Resolves the literal value of a static attribute.
 *
 * @param node - Attribute or directive node.
 * @returns Static attribute value, or an empty string for directives and valueless attributes.
 */
function attributeValue(node: TemplateAttribute): string {
  return !node.directive && node.value ? node.value.value : '';
}

/**
 * Detects the content attribute of a Content-Security-Policy meta element.
 *
 * @param node - Static attribute node to inspect.
 * @returns Whether the node contains a CSP value.
 */
function isContentSecurityPolicyContent(node: AST.VAttribute): boolean {
  if (attributeName(node) !== 'content') {
    return false;
  }

  const startTag = node.parent;
  const element = startTag?.parent;
  if (element?.rawName?.toLowerCase() !== 'meta') {
    return false;
  }

  return startTag.attributes.some(attribute =>
    attributeName(attribute) === 'http-equiv' &&
    attributeValue(attribute).toLowerCase() === 'content-security-policy',
  );
}

// ---- Value normalization ----

/**
 * Splits a regular static attribute value into whitespace-delimited tokens.
 *
 * @param value - Raw attribute value.
 * @returns Normalized attribute tokens.
 */
function normalizeAttributeValue(value: string): string[] {
  return value.trim().split(/\s+/u).filter(Boolean);
}

/**
 * Normalizes CSP content while keeping each directive as an indivisible wrapping token.
 *
 * @param value - Raw Content-Security-Policy value.
 * @returns Normalized CSP directives with their terminating semicolons.
 */
function normalizeCspDirectives(value: string): string[] {
  return value
    .split(';')
    .map(directive => directive.trim().replace(/\s+/gu, ' '))
    .filter(Boolean)
    .map(directive => `${directive};`);
}

/**
 * Splits inline CSS at top-level semicolons without breaking quoted strings or function arguments.
 *
 * The final entry is intentionally marked as unterminated. This preserves whether the source value omitted its
 * trailing semicolon instead of silently adding one during normalization.
 *
 * @param value - Raw inline style value.
 * @returns Parsed declarations with their original terminator state.
 */
function splitStyleDeclarations(value: string): StyleDeclaration[] {
  const declarations: StyleDeclaration[] = [];
  let start = 0;
  const quotedText: QuotedTextState = {quote: '', escaped: false};
  let depth = 0;

  for (let index = 0; index < value.length; index += 1) {
    const character = value[index]!;

    if (consumeQuotedCharacter(quotedText, character)) {
      continue;
    }

    if (character === '(' || character === '[' || character === '{') {
      depth += 1;
      continue;
    }

    if (character === ')' || character === ']' || character === '}') {
      depth = Math.max(0, depth - 1);
      continue;
    }

    if (character === ';' && depth === 0) {
      declarations.push({
        content: value.slice(start, index),
        terminated: true,
      });
      start = index + 1;
    }
  }

  declarations.push({
    content: value.slice(start),
    terminated: false,
  });

  return declarations;
}

/**
 * Advances quote and escape state for one CSS character.
 *
 * @param state - Current quote and escape state to update.
 * @param character - Character being scanned.
 * @returns Whether the character is quoted, escaped, or starts either state.
 */
function consumeQuotedCharacter(state: QuotedTextState, character: string): boolean {
  if (state.escaped) {
    state.escaped = false;
    return true;
  }
  if (character === '\\') {
    state.escaped = true;
    return true;
  }
  if (state.quote) {
    if (character === state.quote) {
      state.quote = '';
    }
    return true;
  }
  if (character === '"' || character === '\'') {
    state.quote = character;
    return true;
  }
  return false;
}

/**
 * Collapses insignificant whitespace in a CSS declaration fragment while preserving quoted content.
 *
 * @param value - CSS fragment to normalize.
 * @returns Whitespace-normalized CSS fragment.
 */
function normalizeStyleWhitespace(value: string): string {
  let normalized = '';
  const quotedText: QuotedTextState = {quote: '', escaped: false};
  let pendingSpace = false;

  for (const character of value.trim()) {
    const copyVerbatim = quotedText.escaped || quotedText.quote !== '' || character === '\\';
    consumeQuotedCharacter(quotedText, character);
    if (copyVerbatim) {
      normalized += character;
      continue;
    }

    if (/\s/u.test(character)) {
      pendingSpace = true;
      continue;
    }

    if (pendingSpace && normalized) {
      normalized += ' ';
    }
    pendingSpace = false;
    normalized += character;
  }

  return normalized;
}

/**
 * Normalizes spacing around the property separator of one inline CSS declaration.
 *
 * @param declaration - Raw declaration without its top-level semicolon.
 * @returns Normalized declaration text.
 */
function normalizeStyleDeclaration(declaration: string): string {
  const separator = declaration.indexOf(':');
  if (separator < 0) {
    return normalizeStyleWhitespace(declaration);
  }

  const property = declaration.slice(0, separator).trim();
  const value = normalizeStyleWhitespace(declaration.slice(separator + 1));
  return `${property}: ${value}`;
}

/**
 * Converts an inline style value into declaration-level wrapping tokens.
 *
 * @param value - Raw inline style value.
 * @returns Normalized declarations with original semicolon termination preserved.
 */
function normalizeStyleDeclarations(value: string): string[] {
  return splitStyleDeclarations(value)
    .map(({content, terminated}) => {
      const declaration = normalizeStyleDeclaration(content);
      return declaration ? `${declaration}${terminated ? ';' : ''}` : '';
    })
    .filter(Boolean);
}

// ---- Line formatting ----

/**
 * Renders one line of a wrapped static attribute.
 *
 * @param name - Attribute name.
 * @param tokens - Value tokens assigned to the line.
 * @param isFirstLine - Whether the line starts with the attribute name and opening quote.
 * @param continuationIndent - Indentation used for continuation lines.
 * @returns Rendered attribute line without the closing quote.
 */
function renderAttributeLine(
  name: string,
  tokens: string[],
  isFirstLine: boolean,
  continuationIndent: number,
): string {
  const content = tokens.join(' ');
  if (isFirstLine) {
    return `${name}="${content}`;
  }

  return `${spaces(continuationIndent)}${content}`;
}

/**
 * Wraps normalized attribute tokens without exceeding the configured line length where possible.
 *
 * @param name - Attribute name.
 * @param tokens - Normalized value tokens.
 * @param baseIndent - Column at which the attribute starts.
 * @param continuationIndent - Indentation used for continuation lines.
 * @param maxLineLength - Preferred maximum source line length.
 * @returns Fully rendered attribute including opening and closing quotes.
 */
function formatAttribute(
  name: string,
  tokens: string[],
  baseIndent: number,
  continuationIndent: number,
  maxLineLength: number,
): string {
  if (tokens.length === 0) {
    return `${name}=""`;
  }

  const lines: string[] = [];
  let currentTokens: string[] = [];

  for (const token of tokens) {
    const proposedTokens = [...currentTokens, token];
    const isFirstLine = lines.length === 0;
    const proposedLine = renderAttributeLine(name, proposedTokens, isFirstLine, continuationIndent);
    // Reserve one column for the closing quote, which is appended after all tokens have been wrapped.
    const proposedLength = (isFirstLine ? baseIndent : 0) + proposedLine.length + 1;

    if (currentTokens.length > 0 && proposedLength > maxLineLength) {
      lines.push(renderAttributeLine(name, currentTokens, isFirstLine, continuationIndent));
      currentTokens = [token];
    } else {
      currentTokens = proposedTokens;
    }
  }

  lines.push(renderAttributeLine(name, currentTokens, lines.length === 0, continuationIndent));
  const lastLine = lines.pop()!;
  lines.push(`${lastLine}"`);

  return lines.join('\n');
}

export default rule;
