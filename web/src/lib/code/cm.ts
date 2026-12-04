// CodeMirror 6, a viewer and an editor, on sin-api's --syn-* colours. Imported only by the Code tab, which is
// itself loaded when the tab is first opened, so none of it is in the boot closure.
import { EditorState, type Extension } from '@codemirror/state';
import { EditorView, highlightActiveLine, keymap, lineNumbers } from '@codemirror/view';
import { defaultKeymap, history, historyKeymap } from '@codemirror/commands';
import { HighlightStyle, syntaxHighlighting } from '@codemirror/language';
import { tags as t } from '@lezer/highlight';

const style = HighlightStyle.define([
	{
		tag: [t.keyword, t.modifier, t.operatorKeyword, t.controlKeyword],
		color: 'var(--syntax-keyword)'
	},
	{ tag: [t.string, t.regexp, t.special(t.string)], color: 'var(--syntax-string)' },
	{ tag: [t.number, t.bool, t.null, t.atom], color: 'var(--syntax-number)' },
	{ tag: [t.propertyName, t.attributeName, t.tagName, t.typeName], color: 'var(--syntax-type)' },
	{
		tag: [t.function(t.variableName), t.function(t.propertyName), t.definition(t.variableName)],
		color: 'var(--syntax-function)'
	},
	{
		tag: [t.comment, t.lineComment, t.blockComment],
		color: 'var(--syntax-comment)',
		fontStyle: 'italic'
	},
	{ tag: [t.punctuation, t.bracket, t.operator], color: 'var(--syntax-punctuation)' }
]);

const theme = EditorView.theme({
	'&': {
		height: '100%',
		fontSize: 'var(--text-label)',
		color: 'var(--syntax-variable)',
		backgroundColor: 'transparent'
	},
	'.cm-scroller': {
		fontFamily: 'var(--font-mono, ui-monospace, monospace)',
		lineHeight: '1.75',
		overflow: 'auto'
	},
	// The column of line numbers: 24px of digits, 16px before them and 18px to the code.
	'.cm-lineNumbers .cm-gutterElement': { minWidth: '24px', padding: '0 18px 0 16px' },
	'.cm-gutters': {
		backgroundColor: 'transparent',
		color: 'var(--muted-foreground)',
		border: 'none'
	},
	'&.cm-focused': { outline: 'none' }
});

/** The language for a file name, loaded on demand; none for a name nobody knows. */
export async function languageFor(name: string): Promise<Extension | null> {
	const ext = name.toLowerCase().split('.').pop() ?? '';
	switch (ext) {
		case 'js':
		case 'mjs':
		case 'cjs':
		case 'jsx':
		case 'ts':
		case 'tsx': {
			const { javascript } = await import('@codemirror/lang-javascript');
			return javascript({ typescript: ext.startsWith('t'), jsx: ext.endsWith('x') });
		}
		case 'json':
			return (await import('@codemirror/lang-json')).json();
		case 'md':
			return (await import('@codemirror/lang-markdown')).markdown();
		case 'css':
			return (await import('@codemirror/lang-css')).css();
		case 'html':
		case 'svelte':
		case 'htm':
			return (await import('@codemirror/lang-html')).html();
		case 'py':
			return (await import('@codemirror/lang-python')).python();
		case 'rs':
			return (await import('@codemirror/lang-rust')).rust();
		default:
			return null;
	}
}

/** The line break a document uses when every break in it is the same, else null (mixed endings are not edited). */
export function lineBreakOf(text: string): '\n' | '\r\n' | null {
	const crlf = (text.match(/\r\n/g) ?? []).length;
	const lf = (text.match(/\n/g) ?? []).length - crlf;
	if (/\r(?!\n)/.test(text)) return null;
	if (crlf && lf) return null;
	return crlf ? '\r\n' : '\n';
}

/** An editable view; `onChange` fires on every edit. The document keeps the file's own line breaks. */
export async function editView(
	parent: HTMLElement,
	doc: string,
	name: string,
	lineBreak: '\n' | '\r\n',
	onChange: () => void
) {
	const language = await languageFor(name).catch(() => null);
	return new EditorView({
		parent,
		state: EditorState.create({
			doc,
			extensions: [
				lineNumbers(),
				highlightActiveLine(),
				history(),
				keymap.of([...defaultKeymap, ...historyKeymap]),
				EditorState.lineSeparator.of(lineBreak),
				EditorView.contentAttributes.of({ 'aria-label': `Editing ${name}` }),
				EditorView.updateListener.of((u) => u.docChanged && onChange()),
				syntaxHighlighting(style),
				theme,
				...(language ? [language] : [])
			]
		})
	});
}

export async function readOnlyView(
	parent: HTMLElement,
	doc: string,
	name: string,
	revealed = false
) {
	const language = await languageFor(name).catch(() => null);
	return new EditorView({
		parent,
		state: EditorState.create({
			doc,
			extensions: [
				lineNumbers(),
				...(revealed ? [highlightActiveLine()] : []),
				EditorState.readOnly.of(true),
				EditorView.editable.of(false),
				EditorView.contentAttributes.of({ tabindex: '0', 'aria-label': `Contents of ${name}` }),
				syntaxHighlighting(style),
				theme,
				...(language ? [language] : [])
			]
		})
	});
}

/** Puts the cursor on 1-based `line` and scrolls it to the middle of the view. */
export function revealLine(view: EditorView, line: number) {
	const at = view.state.doc.line(Math.min(Math.max(line, 1), view.state.doc.lines));
	view.dispatch({
		selection: { anchor: at.from },
		effects: EditorView.scrollIntoView(at.from, { y: 'center' })
	});
}
