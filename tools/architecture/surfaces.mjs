import assert from "node:assert/strict";

// Comments and the contents of strings are blanked by swiftSource. Offsets refer to
// this same code buffer, so multiline calls and nested conditional arguments work.
function ranges(code, pattern, left = "(", right = ")") {
  const found = [];
  for (const match of code.matchAll(pattern)) {
    const start = match.index + match[0].length;
    let depth = 1;
    for (let i = start; i < code.length; i++) {
      if (code[i] === left) depth++;
      if (code[i] === right && --depth === 0) {
        found.push({ start, end: i, body: code.slice(start, i), name: match[1] });
        break;
      }
    }
  }
  return found;
}

const identifiers = (code) => ranges(code, /(?:\.accessibilityIdentifier|\bsetAccessibilityIdentifier)\s*\(/g);
const contains = (at) => ({ start, end }) => start <= at && at < end;

export function swiftBindings(file, sources) {
  const { code, literals } = sources.get(file);
  const read = (name) => sources.get(name + ".swift")?.code ?? "";
  const sites = identifiers(code);
  const helpers = [
    ...ranges(code, /\bfunc\s+(\w+)[^{};]*\{/g, "{", "}"),
    ...ranges(code, /\bvar\s+(\w+)[^{};\n]*\{/g, "{", "}"),
  ];
  const calls = ranges(code, /\b(item|zoomItem|text|labelled|Self)\s*\(/g);
  // Follow private view properties from the rendered body. A surviving declaration
  // for an unmounted menu cannot prove that any of its buttons still exists.
  const views = ranges(code, /\bprivate\s+var\s+(\w+)\s*:\s*some\s+View\s*\{/g, "{", "}");
  const reachable = new Set();
  const visit = (body) => {
    for (const view of views) {
      if (!reachable.has(view) && new RegExp("\\b" + view.name + "\\b").test(body)) {
        reachable.add(view);
        visit(view.body);
      }
    }
  };
  for (const root of helpers.filter((h) => h.name === "body" || !views.some((v) => v.start === h.start))) {
    visit(root.body);
  }
  const result = literals.filter(({ text, offset }) => {
    if (views.some((v) => contains(offset)(v) && !reachable.has(v))) return false;
    const inside = contains(offset);
    if (sites.some(inside)) {
      if (!text.startsWith("shell.command.")) return true;
      // An identifier on a button with its keyboard shortcut deleted is insufficient.
      const button = code.slice(code.lastIndexOf("Button(", offset), offset);
      return button.includes(".keyboardShortcut(");
    }
    const helper = helpers.find(inside)?.name;
    const call = calls.filter(inside).at(-1);
    const before = code.slice(0, offset);
    if (file === "WindowActions.swift" && helper === "surface") {
      const command = before.match(/case\s+\.(\w+):\s*$/)?.[1];
      const menu = read("MainMenu");
      return command && menu.includes("NSUserInterfaceItemIdentifier(WindowActions.surface(of: command))")
        && menu.includes("item(." + command + ",");
    }
    if (file === "MainMenu.swift" && ["item", "zoomItem"].includes(call?.name)) {
      return helpers.some((h) => h.name === call.name && h.body.includes("setAccessibilityIdentifier(surface)"));
    }
    if (file === "DialogSurfaces.swift" && helper === "of" && call?.name === "Self") {
      const sheet = read("DialogSheet");
      const field = [...before.slice(call.start).matchAll(/\b(dialog|fields|actions|dismiss|starts|closes):/g)].at(-1)?.[1];
      return field && /DialogSurfaces\s*\{\s*\.of\(dialog\)/.test(sheet)
        && identifiers(sheet).some(({ body }) => body.includes("surfaces." + field));
    }
    if (file === "DialogSheet.swift" && /let identifier = surfaces.actions[^;{}]*$/.test(before)) {
      return sites.some(({ body }) => body === "identifier");
    }
    if (file === "HistorySurfaces.swift") {
      const menu = read("HistoryMenus");
      if (helper === "surface") return menu.includes("setAccessibilityIdentifier(HistorySurfaces.surface(");
      return helper === "menuItem" && /if let id = HistorySurfaces\.menuItem\([^{}]+\)\s*\{\s*entry\.setAccessibilityIdentifier\(id\)/.test(menu);
    }
    if (file === "ChangeLines.swift" && helper === "surface") {
      return read("ChangesPane").includes(".accessibilityIdentifier(kind.surface)");
    }
    if (file === "CommitRowCell.swift" && call?.name === "labelled") {
      return helpers.some((h) => h.name === "labelled" && h.body.includes("setAccessibilityIdentifier(id)"));
    }
    if (file === "PublishProjectSheet.swift" && call?.name === "text") {
      return helpers.some((h) => h.name === "text" && h.body.includes(".accessibilityIdentifier(surface)"));
    }
    if (!["surface", "dialog", "action", "copy"].includes(helper)) return false;
    return sites.some(({ body }) => new RegExp("^(?:Self\\.)?" + helper + "(?:\\(|$)").test(body.trim()));
  });
  if (file === "DialogSheet.swift" && code.includes(".keyboardShortcut(.cancelAction)")) {
    result.push({ text: "shell.command.dismiss", line: code.slice(0, code.indexOf(".keyboardShortcut(.cancelAction)")).split("\n").length });
  }
  // NSTableView owns arrow navigation and dispatches the two other row actions.
  if (file === "RepositoryTable.swift") {
    const keys = helpers.find((h) => h.name === "keyDown")?.body ?? "";
    for (const [id, binding] of [["open-row", "open?()"], ["toggle-row", "toggle?()"], ["row-navigation", "super.keyDown(with: event)"]]) {
      if (keys.includes(binding)) result.push({ text: "shell.command." + id, line: code.slice(0, code.indexOf(binding)).split("\n").length });
    }
  }
  return result;
}

export function checkSwiftExamples(parse) {
  const menu = 'private var more: some View { Button("Amend") {}.accessibilityIdentifier("changes.commit.amend") }';
  const mounted = (body) => swiftBindings("Fixture.swift", new Map([["Fixture.swift", parse("var body: some View { " + body + " }\n" + menu)]])).length;
  assert.equal(mounted("more"), 1);
  assert.equal(mounted("EmptyView()"), 0);
  const dock = "shell.command.toggle-dock";
  const bound = (code) => swiftBindings("Fixture.swift", new Map([["Fixture.swift", parse(code)]])).some(({ text }) => text === dock);
  const button = 'Button("Dock") { toggle() }';
  const modifier = '.accessibilityIdentifier("' + dock + '")';
  assert(!bound(button + modifier));
  assert(bound(button + '.keyboardShortcut("j", modifiers: .command)' + modifier));
  const list = 'static let surfaces = ["shell.command.toggle-dock"]';
  assert(!bound(list + '\n// .accessibilityIdentifier("' + dock + '")'));
  assert(!bound(list + '\nvar surface: String { "' + dock + '" }'));
  assert(bound('Button().keyboardShortcut("j").accessibilityIdentifier(\n active ? "' + dock + '" : "other")'));
  assert(bound('Button().keyboardShortcut("j").setAccessibilityIdentifier("' + dock + '")'));
  assert(bound('var surface: String { "' + dock + '" }\nButton().accessibilityIdentifier(surface)'));
}

// A Windows control names the syntax it depends on in its ledger owner. Keep only
// runtime expressions and JSX. A type, import, comment or detached string array is
// no evidence. Shortcut registrations must occur in the command scope itself.
export function windowsEvidence(ts, source) {
  const words = new Set();
  const registered = new Set();
  const clicks = new Set();
  function action(node) {
    if (ts.isCallExpression(node)) {
      if (node.expression.getText(source) === "commit") {
        const [scope, amend] = node.arguments;
        if (scope && ts.isStringLiteral(scope)) {
          if (scope.text === "staged" && amend?.kind === ts.SyntaxKind.TrueKeyword) clicks.add("amend");
          if (scope.text === "all" && !amend) clicks.add("commitAll");
        }
      }
      const payload = node.arguments[0];
      if (node.expression.getText(source) === "client.send" && payload && ts.isObjectLiteralExpression(payload)) {
        const field = (name) => payload.properties.find((p) => ts.isPropertyAssignment(p) && p.name.getText(source) === name)?.initializer;
        if (field("kind")?.text === "selectVisible") {
          if (field("on")?.kind === ts.SyntaxKind.TrueKeyword) clicks.add("selectAll");
          if (field("on")?.kind === ts.SyntaxKind.FalseKeyword) clicks.add("selectNone");
        }
      }
    }
    ts.forEachChild(node, action);
  }
  let rendered = false;
  const walk = (node, live = false, scope = false) => {
    if (ts.isTypeNode(node) || ts.isImportDeclaration(node) || ts.isInterfaceDeclaration(node)) return;
    if (ts.isJsxElement(node) || ts.isJsxSelfClosingElement(node)) rendered = live = true;
    if ((ts.isJsxOpeningElement(node) || ts.isJsxSelfClosingElement(node)) &&
        ["MenuItem", "button"].includes(node.tagName.getText(source))) {
      for (const prop of node.attributes.properties) {
        if (ts.isJsxAttribute(prop) && prop.name.getText(source) === "onClick" && prop.initializer) action(prop.initializer);
      }
    }
    if (ts.isCallExpression(node)) {
      live = true;
      if (node.expression.getText(source) === "onDiscard") words.add(node.getText(source).replace(/\s/g, ""));
      if (node.expression.getText(source) === "useCommandScope") scope = true;
    }
    if (ts.isVariableDeclaration(node) && node.name.getText(source) === "EXIT_ICONS") live = true;
    if (ts.isBinaryExpression(node) && node.left.getText(source) === "event.key" && node.right.text === " ") words.add("Space");
    if (ts.isBinaryExpression(node) || ts.isCaseClause(node) || ts.isConditionalExpression(node)) live = true;
    if (live && (ts.isStringLiteralLike(node) || ts.isIdentifier(node) || ts.isJsxText(node) ||
        ts.isTemplateHead(node) || ts.isTemplateMiddle(node) || ts.isTemplateTail(node))) {
      for (const word of node.text.split(/[^a-zA-Z0-9_-]+/).filter(Boolean)) words.add(word);
    }
    if (scope && ts.isPropertyAccessExpression(node) && node.expression.getText(source) === "WINDOW_COMMANDS") {
      registered.add(node.name.text);
    }
    ts.forEachChild(node, (child) => walk(child, live, scope));
  };
  walk(source);
  return { has(anchor, id = "") {
    if (!rendered && source.fileName.endsWith(".tsx")) return false;
    if (id.startsWith("shell.command.") && source.fileName.endsWith("RepositoryDashboardPage.tsx"))
      return registered.has(anchor);
    if (anchor.startsWith("click:")) return clicks.has(anchor.slice(6));
    return anchor.split("+").every((part) => words.has(part));
  } };
}

// Dynamic menus and dialog choices have no literal Windows JSX per action.
// Bind them to the Rust function that supplies their model, excluding tests.
export function rustEvidence(text) {
  const code = text.split("#[cfg(test)]\nmod tests {")[0].replace(/\/\/[^\n]*/g, "").replace(/\/\*[\s\S]*?\*\//g, "");
  const functions = ranges(code, /\bfn\s+(\w+)[^{};]*\{/g, "{", "}");
  return { has(anchor) {
    const [name, token] = anchor.split("#");
    return functions.some((f) => f.name === name && (!token || (token.startsWith("action(") ? f.body.includes(token) : new RegExp("\\b" + token + "\\b").test(f.body))));
  } };
}

export function checkWindowsExamples(ts) {
  const check = (code) => windowsEvidence(ts, ts.createSourceFile(
    "RepositoryDashboardPage.tsx", code, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX,
  ));
  const prefix = 'const names = ["deleteWorkspace"]; // <Button onClick={deleteWorkspace} />\n';
  assert(!check(prefix + "const item = <Button/>;").has("deleteWorkspace"));
  assert(check(prefix + "const item = <Button onClick={deleteWorkspace}/>;").has("deleteWorkspace"));
  const amend = '<MenuItem onClick={() => commit("staged", true)}>Amend</MenuItem>';
  assert(check(amend).has("click:amend"));
  assert(!check('const commit = (scope, amend) => send({amend}); const item = <MenuItem />;').has("click:amend"));
  const select = '<button onClick={() => client.send({kind:"selectVisible",on:true})}/>';
  assert(check(select).has("click:selectAll"));
  assert(!check(select).has("click:selectNone"));
  assert(check(select.replace("true", "false")).has("click:selectNone"));
  const stale = 'const key = WINDOW_COMMANDS.push; const item = <Button/>;';
  assert(!check(stale).has("push", "shell.command.push"));
  assert(check(stale + "useCommandScope([batch(WINDOW_COMMANDS.push)])").has("push", "shell.command.push"));
  assert(!rustEvidence("fn branch_menu() {} fn tag_menu() { MenuAction::Delete }").has("branch_menu#MenuAction::Delete"));
}
