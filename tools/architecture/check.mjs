#!/usr/bin/env node

import { swiftBindings, checkSwiftExamples, windowsEvidence, checkWindowsExamples, rustEvidence } from "./surfaces.mjs";
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(scriptDir, "../..");
const appRoot = path.join(root, "app/src");
const hostRoot = path.join(root, "app/src-tauri/src");
const rulesRoot = path.join(root, "shared/rules/src");
const clientRoot = path.join(root, "shared/client/src");
const adaptersRoot = path.join(root, "shared/adapters/src");
const coreRoot = path.join(root, "core/src");
const requireFromApp = createRequire(path.join(root, "app/package.json"));
const ts = requireFromApp("typescript");
const failures = [];

const fail = (message) => failures.push(message);
const slash = (value) => value.split(path.sep).join("/");
const relative = (base, value) => slash(path.relative(base, value));

function filesUnder(directory, accept) {
  const out = [];
  if (!fs.existsSync(directory)) return out;
  const visit = (current) => {
    for (const entry of fs.readdirSync(current, { withFileTypes: true })) {
      const target = path.join(current, entry.name);
      if (entry.isDirectory()) visit(target);
      else if (accept(target)) out.push(target);
    }
  };
  visit(directory);
  return out.sort();
}

function isTestFile(file) {
  const name = slash(file);
  return /\.(?:test|spec)\.[cm]?[jt]sx?$/.test(name) || name.includes("/__tests__/");
}

function stripCssComments(source) {
  return source.replace(/\/\*[\s\S]*?\*\//g, "");
}

// This deliberately recognizes only GitDash's one documented OS-selector contract rather than
// attempting to parse the full CSS grammar. Braces are enough to isolate ordinary selector
// preludes, including rules nested in media queries.
function cssRulePreludes(source) {
  const text = stripCssComments(source);
  const out = [];
  let start = 0;
  for (let index = 0; index < text.length; index += 1) {
    if (text[index] === "{") {
      out.push(text.slice(start, index).trim());
      start = index + 1;
    } else if (text[index] === "}") {
      start = index + 1;
    }
  }
  return out.filter((prelude) => prelude && !prelude.startsWith("@"));
}

function cssRules(source) {
  const text = stripCssComments(source);
  const rules = [];
  const stack = [];
  let segmentStart = 0;
  for (let index = 0; index < text.length; index += 1) {
    if (text[index] === "{") {
      stack.push({ prelude: text.slice(segmentStart, index).trim(), bodyStart: index + 1 });
      segmentStart = index + 1;
    } else if (text[index] === "}") {
      const rule = stack.pop();
      if (rule && rule.prelude && !rule.prelude.startsWith("@")) {
        rules.push({ prelude: rule.prelude, body: text.slice(rule.bodyStart, index) });
      }
      segmentStart = index + 1;
    }
  }
  return rules;
}

function cssSelectorBranches(prelude) {
  const branches = [];
  let start = 0;
  let parentheses = 0;
  let brackets = 0;
  let quote = null;
  for (let index = 0; index < prelude.length; index += 1) {
    const char = prelude[index];
    if (quote !== null) {
      if (char === quote && prelude[index - 1] !== "\\") quote = null;
    } else if (char === '"' || char === "'") {
      quote = char;
    } else if (char === "(") {
      parentheses += 1;
    } else if (char === ")") {
      parentheses -= 1;
    } else if (char === "[") {
      brackets += 1;
    } else if (char === "]") {
      brackets -= 1;
    } else if (char === "," && parentheses === 0 && brackets === 0) {
      branches.push(prelude.slice(start, index).trim());
      start = index + 1;
    }
  }
  branches.push(prelude.slice(start).trim());
  return branches.filter(Boolean);
}

function dataAttributeValuesInSelector(selector, attributeName) {
  const values = new Set();
  const attribute = new RegExp(
    `\\[\\s*data-${attributeName}\\s*=\\s*(?:"([^"]+)"|'([^']+)'|([a-zA-Z-]+))\\s*\\]`,
    "g",
  );
  for (const match of selector.matchAll(attribute)) {
    values.add(match[1] ?? match[2] ?? match[3]);
  }
  return values;
}

const webOwners = new Map();

function checkTypeScript() {
  const configPath = path.join(root, "app/tsconfig.json");
  const loaded = ts.readConfigFile(configPath, ts.sys.readFile);
  if (loaded.error) {
    fail(`cannot read app/tsconfig.json: ${loaded.error.messageText}`);
    return;
  }
  const config = ts.parseJsonConfigFileContent(loaded.config, ts.sys, path.dirname(configPath));
  const program = ts.createProgram(config.fileNames, config.options);
  const typeChecker = program.getTypeChecker();
  const appRootPrefix = `${slash(appRoot)}/`;
  const sources = program
    .getSourceFiles()
    .filter((source) => slash(source.fileName).startsWith(appRootPrefix));
  for (const source of sources) webOwners.set(relative(root, source.fileName), source);
  const sourceNames = new Set(sources.map((source) => path.normalize(source.fileName)));
  const edges = new Map(sources.map((source) => [path.normalize(source.fileName), []]));
  const reexports = [];
  const tauriImports = [];
  const facadeDeclarations = [];
  const legacyPlatformSources = [];
  const repositoryListRules = [];
  const engineArgumentUses = [];
  // What the list consists of and its order are the Rust client's. A feature that is still
  // TypeScript may pick repositories for its own work, but nothing here orders them, and what
  // draws them takes them as they come.
  const orders = new Set(["sort", "toSorted", "reverse", "toReversed"]);
  const picks = new Set(["filter", "find", "findIndex", "findLast", "reduce", "some", "every"]);
  const listed = new Set(["Repo", "Row", "Place", "GroupView"]);
  const decidesTheList = (source, node) => {
    if (!ts.isCallExpression(node) || !ts.isPropertyAccessExpression(node.expression)) return null;
    const method = node.expression.name.text;
    const draws = /^(?:pages|widgets|entities)\//.test(relative(appRoot, source.fileName));
    if (!orders.has(method) && !(draws && picks.has(method))) return null;
    const list = typeChecker.getTypeAtLocation(node.expression.expression);
    const element = typeChecker.getIndexTypeOfType(list, ts.IndexKind.Number);
    const name = element?.aliasSymbol?.name ?? element?.symbol?.name;
    return listed.has(name) ? `${name}[].${method}` : null;
  };
  // Every argument the engine's parser knows. Only the Rust client starts the engine, so none of
  // them is written anywhere in the interface, tests included.
  const engineArguments = new Set(
    [...fs.readFileSync(path.join(coreRoot, "interfaces/cli/parse.rs"), "utf8").matchAll(
      /"(--[a-z][a-z0-9-]*)"/g,
    )].map((match) => match[1]),
  );
  if (engineArguments.size === 0) fail("no engine arguments found in core/src/interfaces/cli/parse.rs");
  const namesEngineArgument = (text) =>
    text.split(/[\s=]+/).some((word) => engineArguments.has(word));

  const resolveImport = (source, specifier) => {
    const resolved = ts.resolveModuleName(
      specifier,
      source.fileName,
      config.options,
      ts.sys,
    ).resolvedModule?.resolvedFileName;
    return resolved ? path.normalize(resolved.replace(/\.d\.ts$/, ".ts")) : null;
  };

  const addImport = (source, specifier) => {
    const target = resolveImport(source, specifier);
    if (!target) return;
    if (sourceNames.has(target)) edges.get(path.normalize(source.fileName)).push(target);
  };

  for (const source of sources) {
    if (!isTestFile(source.fileName)) {
      const text = source.getFullText();
      const readsUserAgent =
        /\bnavigator\s*\.\s*userAgent\b/.test(text) ||
        /\bnavigator\s*\[\s*["']userAgent["']\s*\]/.test(text);
      const readsNavigatorPlatform =
        /\bnavigator\s*\.\s*platform\b/.test(text) ||
        /\bnavigator\s*\[\s*["']platform["']\s*\]/.test(text) ||
        /\bnavigator\s*\.\s*userAgentData\s*(?:\?\.|\.)\s*platform\b/.test(text) ||
        /\bnavigator\s*\.\s*userAgentData\s*(?:\?\.)?\[\s*["']platform["']\s*\]/.test(text) ||
        /\bnavigator\s*\[\s*["']userAgentData["']\s*\]\s*(?:\?\.|\.)\s*platform\b/.test(text) ||
        /\bnavigator\s*\[\s*["']userAgentData["']\s*\]\s*(?:\?\.)?\[\s*["']platform["']\s*\]/.test(text);
      const usesDataOs =
        /\bdata-os\b/.test(text) ||
        /\bdataset\s*\.\s*os\b/.test(text) ||
        /\bdataset\s*\[\s*["']os["']\s*\]/.test(text);
      if (readsUserAgent || readsNavigatorPlatform || usesDataOs) {
        legacyPlatformSources.push({
          source: source.fileName,
          reason: readsUserAgent
            ? "navigator.userAgent"
            : readsNavigatorPlatform
              ? "a navigator platform field"
              : "data-os",
        });
      }
    }
    const production =
      !isTestFile(source.fileName) &&
      !relative(appRoot, source.fileName).startsWith("test-support/");
    const visit = (node) => {
      if (production) {
        const decided = decidesTheList(source, node);
        if (decided) repositoryListRules.push({ source: source.fileName, decided });
      }
      if (
        (ts.isStringLiteralLike(node) || ts.isTemplateHead(node) || ts.isTemplateMiddle(node) ||
          ts.isTemplateTail(node)) &&
        !relative(appRoot, source.fileName).startsWith("client/generated/") &&
        namesEngineArgument(node.text)
      ) {
        engineArgumentUses.push({ source: source.fileName, argument: node.text });
      }
      if (ts.isExportDeclaration(node)) {
        const specifier =
          node.moduleSpecifier && ts.isStringLiteral(node.moduleSpecifier)
            ? node.moduleSpecifier.text
            : "<local export list>";
        reexports.push({ source: source.fileName, specifier });
        if (node.moduleSpecifier && ts.isStringLiteral(node.moduleSpecifier)) {
          if (node.moduleSpecifier.text.startsWith("@tauri-apps/")) {
            tauriImports.push({ source: source.fileName, specifier: node.moduleSpecifier.text });
          }
          addImport(source, node.moduleSpecifier.text);
        }
      } else if (
        ts.isImportDeclaration(node) &&
        node.moduleSpecifier &&
        ts.isStringLiteral(node.moduleSpecifier)
      ) {
        if (node.moduleSpecifier.text.startsWith("@tauri-apps/")) {
          tauriImports.push({ source: source.fileName, specifier: node.moduleSpecifier.text });
        }
        addImport(source, node.moduleSpecifier.text);
      } else if (
        ts.isCallExpression(node) &&
        node.expression.kind === ts.SyntaxKind.ImportKeyword &&
        node.arguments.length === 1 &&
        ts.isStringLiteral(node.arguments[0])
      ) {
        if (node.arguments[0].text.startsWith("@tauri-apps/")) {
          tauriImports.push({ source: source.fileName, specifier: node.arguments[0].text });
        }
        addImport(source, node.arguments[0].text);
      }
      if (
        (ts.isClassDeclaration(node) ||
          ts.isInterfaceDeclaration(node) ||
          ts.isTypeAliasDeclaration(node) ||
          ts.isFunctionDeclaration(node)) &&
        node.name &&
        /Facade$/.test(node.name.text)
      ) {
        facadeDeclarations.push({ source: source.fileName, name: node.name.text });
      }
      ts.forEachChild(node, visit);
    };
    visit(source);
  }

  for (const entry of reexports) {
    fail(
      `frontend re-export facade is forbidden: ${relative(appRoot, entry.source)} -> ${entry.specifier}`,
    );
  }
  for (const entry of facadeDeclarations) {
    fail(`frontend facade declaration is forbidden: ${relative(appRoot, entry.source)} -> ${entry.name}`);
  }
  // `client/` is the interface's one way to Rust and to the shell around it.
  for (const entry of tauriImports) {
    const rel = relative(appRoot, entry.source);
    if (!rel.startsWith("client/")) {
      fail(`Tauri is reached only through app/src/client: ${rel} -> ${entry.specifier}`);
    }
  }
  // Both interfaces draw the client's views, so neither can decide from an engine record.
  const engineContract = path.join(appRoot, "client/generated/engine") + path.sep;
  for (const [file, targets] of edges) {
    if (file.startsWith(engineContract)) continue;
    for (const target of targets.filter((candidate) => candidate.startsWith(engineContract))) {
      fail(
        `the interface reads the client's views, not the engine's records: ${relative(appRoot, file)} -> ${relative(appRoot, target)}`,
      );
    }
  }
  for (const entry of legacyPlatformSources) {
    fail(
      `frontend platform identity must come from the Rust host, not ${entry.reason}: ${relative(appRoot, entry.source)}`,
    );
  }

  for (const { source, decided } of repositoryListRules) {
    fail(
      `the Rust client decides which repositories are listed and in what order: ${relative(appRoot, source)} -> ${decided}`,
    );
  }
  for (const { source, argument } of engineArgumentUses) {
    fail(`only the Rust client speaks to the engine: ${relative(appRoot, source)} -> ${argument}`);
  }
  // Each capability lists its own intents, and they reach Rust as one flat list told apart by
  // `kind`. One used twice would always go to the same capability.
  const hostContract = program.getSourceFile(
    path.join(appRoot, "client/generated/host/commands.ts"),
  );
  const intentOwners = new Map();
  for (const statement of hostContract?.statements ?? []) {
    if (!ts.isTypeAliasDeclaration(statement) || !/.Intent$/.test(statement.name.text)) continue;
    const owner = statement.name.text;
    for (const intent of typeChecker.getTypeAtLocation(statement).types ?? [
      typeChecker.getTypeAtLocation(statement),
    ]) {
      const kind = intent.getProperty("kind");
      const name = kind && typeChecker.getTypeOfSymbol(kind).value;
      if (intentOwners.has(name)) {
        fail(`two capabilities use one intent: ${name} in ${intentOwners.get(name)} and ${owner}`);
      }
      intentOwners.set(name, owner);
    }
  }
  if (intentOwners.size === 0) fail("no intents found in client/generated/host/commands.ts");

  // The settings file is the Rust client's alone: no TypeScript reads or writes it.
  for (const file of filesUnder(appRoot, (file) => /\.tsx?$/.test(file))) {
    if (file.includes(`${path.sep}client${path.sep}generated${path.sep}`)) continue;
    if (/\bsettings(Save|Load)\b/.test(fs.readFileSync(file, "utf8"))) {
      fail(
        `TypeScript touches the settings file, which is the Rust client's: ${path.relative(appRoot, file)}`,
      );
    }
  }

  const allowedRoots = new Set([
    "app",
    "pages",
    "widgets",
    "features",
    "entities",
    "client",
    "shared",
    "test-support",
  ]);
  const ownerChildren = {
    app: new Set(["bootstrap", "composition", "lifecycle", "orchestration", "styles"]),
    pages: new Set(["repository-dashboard"]),
    widgets: new Set(["repository-detail", "repository-list"]),
    features: new Set([
      "agent-chat",
      "credentials",
      "file-editor",
      "git-log",
      "history",
      "remote-sync",
      "repository-publishing",
      "repository-trust",
      "stashes",
      "terminal",
      "working-tree",
      "worktrees",
    ]),
    entities: new Set(["change", "client", "history", "operation", "repository"]),
    client: new Set(["ClientMirror.test.ts", "ClientMirror.ts", "doors.ts", "generated", "host", "terminal.ts"]),
    shared: new Set(["lib", "platform", "ui"]),
  };
  const featureSections = {
    "agent-chat": new Set(["model", "ui"]),
    credentials: new Set(["ui"]),
    "file-editor": new Set(["model", "ui"]),
    "git-log": new Set(["ui"]),
    history: new Set(["model", "ui"]),
    "remote-sync": new Set(["ui"]),
    "repository-publishing": new Set(["ui"]),
    "repository-trust": new Set(["ui"]),
    stashes: new Set(["ui"]),
    terminal: new Set(["ui"]),
    "working-tree": new Set(["model", "ui"]),
    worktrees: new Set(["ui"]),
  };
  const allowedCompositionFiles = new Set([
    "app/composition/ApplicationStore.ts",
    "app/composition/DashboardEffects.ts",
    "app/composition/DesktopEffects.ts",
  ]);
  const allowedEdges = {
    app: new Set(["app", "pages", "widgets", "features", "entities", "client", "shared"]),
    pages: new Set(["pages", "widgets", "features", "entities", "client", "shared"]),
    widgets: new Set(["widgets", "features", "entities", "client", "shared"]),
    features: new Set(["features", "entities", "client", "shared"]),
    entities: new Set(["entities", "client", "shared"]),
    client: new Set(["client", "entities", "shared"]),
    shared: new Set(["shared"]),
    "test-support": new Set([
      "test-support",
      "app",
      "pages",
      "widgets",
      "features",
      "entities",
      "client",
      "shared",
    ]),
  };

  const codeFiles = filesUnder(appRoot, (entry) => /\.[cm]?[jt]sx?$/.test(entry));
  const cssFiles = filesUnder(appRoot, (entry) => entry.endsWith(".css"));
  const ownedFiles = [...codeFiles, ...cssFiles];

  const mainFile = path.join(appRoot, "app/bootstrap/main.tsx");
  const mainSource = program.getSourceFile(mainFile);
  if (!mainSource) {
    fail("frontend composition root is missing from the TypeScript program: app/bootstrap/main.tsx");
  } else {
    const styleImports = mainSource.statements
      .filter(
        (statement) =>
          ts.isImportDeclaration(statement) &&
          ts.isStringLiteral(statement.moduleSpecifier) &&
          statement.moduleSpecifier.text.endsWith(".css"),
      )
      .map((statement) => statement.moduleSpecifier.text);
    const expectedEdges = [
      "@/app/styles/foundation.css",
      "@/app/styles/ios27-portable.css",
      "@/app/styles/platform-windows.css",
    ];
    for (const expected of expectedEdges) {
      if (styleImports.filter((entry) => entry === expected).length !== 1) {
        fail(`frontend composition root must import exactly one ${expected}`);
      }
    }
    const orderedEdges = [styleImports[0], styleImports[1], styleImports.at(-1)];
    if (orderedEdges.some((entry, index) => entry !== expectedEdges[index])) {
      fail(
        "frontend CSS order must be foundation -> ios27-portable -> owner CSS -> platform-windows",
      );
    }
    if (styleImports.length <= 3) {
      fail("frontend CSS order must retain owner styles between ios27-portable and platform-windows");
    }
  }

  const platformStyleOwners = new Map([["app/styles/platform-windows.css", "windows"]]);
  for (const file of cssFiles) {
    const rel = relative(appRoot, file);
    const text = fs.readFileSync(file, "utf8");
    if (/\bdata-os\b/.test(text)) {
      fail(`legacy data-os is forbidden in production CSS: ${rel}`);
    }
    for (const prelude of cssRulePreludes(text)) {
      for (const selector of cssSelectorBranches(prelude)) {
        const mentionsPlatform = /\[\s*data-(?:platform|native-shell)(?:\s|=|\])/.test(selector);
        const owner = platformStyleOwners.get(rel);
        if (!owner) {
          if (!mentionsPlatform) continue;
          fail(`OS-specific CSS selector is outside a platform stylesheet: ${rel} -> ${selector}`);
          continue;
        }
        if (!mentionsPlatform) {
          fail(`platform stylesheet selector is not scoped to its runtime: ${rel} -> ${selector}`);
          continue;
        }
        const platformValues = dataAttributeValuesInSelector(selector, "platform");
        if (platformValues.size === 0) {
          fail(`platform stylesheet selector must name its own data-platform value: ${rel} -> ${selector}`);
        }
        for (const value of platformValues) {
          if (value !== owner) {
            fail(`platform stylesheet selects another runtime: ${rel} -> ${value}`);
          }
        }
        for (const value of dataAttributeValuesInSelector(selector, "native-shell")) {
          if (value !== owner) {
            fail(`platform stylesheet selects another native shell: ${rel} -> ${value}`);
          }
        }
      }
    }
  }

  const windowsTerms = /\b(?:Segoe\s+UI|Explorer|Mica|Acrylic)\b/i;
  for (const file of cssFiles) {
    const rel = relative(appRoot, file);
    if (rel === "app/styles/platform-windows.css") continue;
    const text = stripCssComments(fs.readFileSync(file, "utf8"));
    if (windowsTerms.test(text)) {
      fail(`Windows presentation term leaks into shared CSS: ${rel}`);
    }
  }

  // The WebView does not expose AppKit or WinUI control/material primitives. Keep the portable
  // presentation honest: persistent and transient web surfaces may use opaque fills, borders,
  // focus rings, and ordinary overlay separation, but never simulated native glass. Interaction
  // states must change colour instead of lifting or shrinking a WebView control.
  const simulatedNativeTerms = [
    [/--material-glass(?:-strong)?\b/, "simulated glass material token"],
    [/--glass-[a-z-]*\b/, "simulated glass effect token"],
    [/--shadow-glass\b/, "simulated glass shadow token"],
    [/--shadow-card\b/, "persistent card elevation token"],
    [/--control-shadow\b/, "raised control shadow token"],
    [/(?:^|[;{])\s*(?:-webkit-)?backdrop-filter\s*:/m, "backdrop-filter material simulation"],
  ];
  for (const file of cssFiles) {
    const rel = relative(appRoot, file);
    const text = stripCssComments(fs.readFileSync(file, "utf8"));
    for (const [term, description] of simulatedNativeTerms) {
      if (term.test(text)) {
        fail(`portable CSS contains ${description}: ${rel}`);
      }
    }
    if (/\bradial-gradient\s*\(/.test(text)) {
      fail(`portable CSS contains an ambient material gradient: ${rel}`);
    }
    for (const { prelude, body } of cssRules(text)) {
      const interactionState = /:(?:active|hover)\b/.test(prelude);
      const liftOrScale =
        /\btransform\s*:[^;{}]*(?:translate(?:3d|Y)?|scale(?:3d|X|Y)?)\s*\(/.test(body) ||
        /(?:^|;)\s*(?:translate|scale)\s*:(?!\s*(?:none|initial|inherit|unset)\b)/m.test(body);
      if (interactionState && liftOrScale) {
        fail(`portable CSS interaction lifts or scales a WebView control: ${rel} -> ${prelude}`);
      }
    }
  }

  for (const file of codeFiles) {
    if (!sourceNames.has(path.normalize(file))) {
      fail(`frontend source is outside app/tsconfig.json: ${relative(appRoot, file)}`);
    }
  }

  const pageOwners = new Set();
  for (const file of ownedFiles) {
    const rel = relative(appRoot, file);
    const parts = rel.split("/");
    const layer = parts[0];
    if (parts.length === 1) {
      fail(`frontend source file has no owner directory: ${rel}`);
    } else if (!allowedRoots.has(layer)) {
      fail(`unknown frontend owner root: ${rel}`);
    } else if (ownerChildren[layer] && !ownerChildren[layer].has(parts[1])) {
      fail(`unknown ${layer} owner: ${rel}`);
    }
    if (
      layer === "pages" &&
      parts.length > 1 &&
      /\.[cm]?[jt]sx?$/.test(file) &&
      !isTestFile(file)
    ) {
      pageOwners.add(parts[1]);
    }
    if (/^index\.[cm]?[jt]sx?$/.test(parts.at(-1))) {
      fail(`barrel/index file is forbidden: ${rel}`);
    }
    if (/Facade\.[cm]?[jt]sx?$/.test(parts.at(-1))) {
      fail(`frontend facade file is forbidden: ${rel}`);
    }
    if (layer === "features" && parts.length > 2) {
      const sections = featureSections[parts[1]];
      if (!sections) {
        fail(`feature has no declared sections in featureSections: ${rel}`);
      } else if (!sections.has(parts[2])) {
        fail(`unknown ${parts[1]} feature section: ${rel}`);
      }
    }
    if (rel.startsWith("app/composition/__tests__/")) {
      fail(`composition catch-all test must move beside its semantic owner: ${rel}`);
    } else if (
      rel.startsWith("app/composition/") &&
      !isTestFile(file) &&
      !allowedCompositionFiles.has(rel)
    ) {
      fail(`non-composition implementation remains in app/composition: ${rel}`);
    }
    if (rel.startsWith("client/generated/") && !["engine", "host"].includes(parts[2])) {
      fail(`unknown generated contract producer: ${rel}`);
    }
    // A controller-shaped filename must name something the file actually declares. Deliberately
    // not extended to components: multi-export .tsx files are legitimate.
    const controllerShaped = parts.at(-1).match(/^(\w+(?:Controllers?|Coordinator|Runtime))\.ts$/);
    if (controllerShaped && !isTestFile(file)) {
      const declared = new RegExp(
        `export\\s+(?:abstract\\s+)?(?:interface|type|class|const|function)\\s+${controllerShaped[1]}\\b`,
      );
      if (!declared.test(fs.readFileSync(file, "utf8"))) {
        fail(`file name declares no matching symbol: ${rel} -> ${controllerShaped[1]}`);
      }
    }
  }
  if (pageOwners.size !== 1 || !pageOwners.has("repository-dashboard")) {
    fail(
      `frontend must have exactly one repository-dashboard page owner; found: ${[...pageOwners].sort().join(", ") || "none"}`,
    );
  }

  const doorsFile = path.normalize(path.join(appRoot, "client/doors.ts"));
  for (const [source, targets] of edges) {
    const rel = relative(appRoot, source);
    if (isTestFile(source) || !targets.includes(doorsFile)) continue;
    if (!/^(?:app|client|test-support)\//.test(rel)) {
      fail(`only the application and app/src/client call the shared client: ${rel}`);
    }
  }

  for (const [source, targets] of edges) {
    if (isTestFile(source)) continue;
    const from = relative(appRoot, source).split("/");
    const fromLayer = from[0];
    for (const target of targets) {
      const to = relative(appRoot, target).split("/");
      const toLayer = to[0];
      if (toLayer === "test-support" && fromLayer !== "test-support") {
        fail(`production imports test support: ${relative(appRoot, source)} -> ${relative(appRoot, target)}`);
        continue;
      }
      if (!allowedEdges[fromLayer]?.has(toLayer)) {
        fail(`forbidden frontend edge: ${relative(appRoot, source)} -> ${relative(appRoot, target)}`);
      } else if (
        toLayer === "client" &&
        ["pages", "widgets", "entities"].includes(fromLayer) &&
        to[1] !== "generated"
      ) {
        // What draws takes the generated shapes from here and its effects from its parent.
        fail(`forbidden frontend edge: ${relative(appRoot, source)} -> ${relative(appRoot, target)}`);
      }
      if (
        fromLayer === toLayer &&
        ["pages", "widgets", "features"].includes(fromLayer) &&
        from[1] !== to[1]
      ) {
        fail(
          `sibling ${fromLayer} dependency is forbidden: ${relative(appRoot, source)} -> ${relative(appRoot, target)}`,
        );
      }
      if (fromLayer === "app" && toLayer === "app") {
        const allowedAppEdges = {
          bootstrap: new Set(["bootstrap", "composition"]),
          composition: new Set(["composition", "lifecycle", "orchestration"]),
          lifecycle: new Set(["lifecycle"]),
          orchestration: new Set(["orchestration"]),
        };
        if (!allowedAppEdges[from[1]]?.has(to[1])) {
          fail(`forbidden internal app edge: ${relative(appRoot, source)} -> ${relative(appRoot, target)}`);
        }
        if (
          from[1] === "orchestration" &&
          to[1] === "orchestration" &&
          from[2] !== to[2]
        ) {
          fail(
            `sibling app orchestration dependency is forbidden: ${relative(appRoot, source)} -> ${relative(appRoot, target)}`,
          );
        }
      }
    }
  }

  const visiting = new Set();
  const visited = new Set();
  const stack = [];
  const cycles = new Set();
  const visit = (source) => {
    visiting.add(source);
    stack.push(source);
    for (const target of edges.get(source) ?? []) {
      if (!visited.has(target) && !visiting.has(target)) visit(target);
      else if (visiting.has(target)) {
        const start = stack.indexOf(target);
        cycles.add(stack.slice(start).concat(target).map((file) => relative(appRoot, file)).join(" -> "));
      }
    }
    stack.pop();
    visiting.delete(source);
    visited.add(source);
  };
  for (const source of edges.keys()) if (!visited.has(source)) visit(source);
  for (const cycle of cycles) fail(`frontend import cycle: ${cycle}`);

  const generatedRoot = path.join(appRoot, "client/generated");
  for (const file of filesUnder(generatedRoot, (entry) => /\.[cm]?[jt]s$/.test(entry))) {
    const text = fs.readFileSync(file, "utf8");
    if (!/^\/\/ This file (?:has been|was) generated/.test(text)) {
      fail(`generated contract lacks generator banner: ${relative(appRoot, file)}`);
    }
    const trailingLine = text.split("\n").findIndex((line) => /[\t ]+$/.test(line));
    if (trailingLine !== -1) {
      fail(
        `generated contract has trailing whitespace: ${relative(appRoot, file)}:${trailingLine + 1}`,
      );
    }
  }

  for (const file of cssFiles) {
    const rel = relative(appRoot, file);
    const layer = rel.split("/")[0];
    if (!["app", "pages", "widgets", "features", "entities", "shared"].includes(layer)) {
      fail(`CSS has no presentation owner: ${rel}`);
    }
  }

  // A class declared by one feature's stylesheet must not be rendered by another feature. The
  // compiler cannot see this: the coupling is a string, so it passed every import rule while
  // agent-chat was drawing itself entirely out of working-tree's stylesheet.
  //
  // Only feature-to-feature is checked. `app/styles` and `shared/ui` are the shared vocabulary
  // by design, an entity's presentation primitive is meant to be rendered by every surface that
  // shows that entity, and a widget's chrome is filled in by the features it composes.
  const featureClassOwner = new Map();
  for (const file of cssFiles) {
    const parts = relative(appRoot, file).split("/");
    if (parts[0] !== "features") continue;
    for (const match of fs.readFileSync(file, "utf8").matchAll(/^\.([a-zA-Z][\w-]*)/gm)) {
      if (!featureClassOwner.has(match[1])) featureClassOwner.set(match[1], parts[1]);
    }
  }
  for (const file of codeFiles) {
    const parts = relative(appRoot, file).split("/");
    if (parts[0] !== "features") continue;
    const text = fs.readFileSync(file, "utf8");
    for (const match of text.matchAll(/className="([^"{]*)"/g)) {
      for (const name of match[1].split(/\s+/).filter(Boolean)) {
        const owner = featureClassOwner.get(name);
        if (owner && owner !== parts[1]) {
          fail(
            `feature renders another feature's class: ${relative(appRoot, file)} -> .${name} (features/${owner})`,
          );
        }
      }
    }
  }
}

function stripCfgTestItems(source) {
  let text = source;
  let search = 0;
  while ((search = text.indexOf("#[cfg(test)]", search)) !== -1) {
    const open = text.indexOf("{", search);
    const semicolon = text.indexOf(";", search);
    if (open === -1 || (semicolon !== -1 && semicolon < open)) {
      const end = semicolon === -1 ? search + 12 : semicolon + 1;
      text = `${text.slice(0, search)}${" ".repeat(end - search)}${text.slice(end)}`;
      continue;
    }
    let depth = 0;
    let end = open;
    for (; end < text.length; end += 1) {
      if (text[end] === "{") depth += 1;
      else if (text[end] === "}" && --depth === 0) {
        end += 1;
        break;
      }
    }
    text = `${text.slice(0, search)}${" ".repeat(end - search)}${text.slice(end)}`;
  }
  return text;
}

function stripRustComments(source) {
  return source
    .replace(/\/\*[\s\S]*?\*\//g, (comment) => " ".repeat(comment.length))
    .replace(/\/\/[^\r\n]*/g, (comment) => " ".repeat(comment.length));
}

// Blanks string and character literals so brace counting cannot be thrown off by a `{` inside
// text. Format strings such as `"{}"` balance out, but `"{"` alone would not.
function blankRustLiterals(source) {
  return source.replace(/"(?:[^"\\]|\\[\s\S])*"|'(?:[^'\\]|\\[\s\S])*'/g, (literal) =>
    " ".repeat(literal.length),
  );
}

// Every `mod name { … }` written inline in a file, with the span it encloses. Code inside one
// sits a module deeper than the file itself, so `super::` from there climbs to the file.
function inlineModuleRanges(text) {
  const braces = blankRustLiterals(text);
  const ranges = [];
  const declaration = /\bmod\s+([a-z_][a-z0-9_]*)\s*\{/g;
  let match;
  while ((match = declaration.exec(braces)) !== null) {
    const open = match.index + match[0].length - 1;
    let depth = 0;
    let end = open;
    for (; end < braces.length; end += 1) {
      if (braces[end] === "{") depth += 1;
      else if (braces[end] === "}" && --depth === 0) break;
    }
    ranges.push({ name: match[1], start: match.index, end });
  }
  return ranges;
}

// The module path of a file, relative to its owner root. `mod.rs`, `lib.rs` and `main.rs` name
// the directory they sit in rather than a module of their own, so they contribute no segment.
function moduleSegments(rel) {
  const segments = rel.replace(/\.rs$/, "").split("/");
  if (["mod", "lib", "main"].includes(segments.at(-1))) segments.pop();
  return segments;
}

// Rewrites `self::` and `super::` chains to their absolute `crate::` spelling so every rule below
// sees one path form. Without this a file could reach a forbidden layer through the relative
// spelling and pass every check that matches `crate::`.
function absolutizeRustPaths(text, fileSegments) {
  const inline = inlineModuleRanges(text);
  return text.replace(/\b(?:(?:super::)+|self::)/g, (match, offset) => {
    const enclosing = inline
      .filter((range) => offset > range.start && offset < range.end)
      .map((range) => range.name);
    const here = [...fileSegments, ...enclosing];
    const climbs = match.startsWith("self") ? 0 : match.split("super::").length - 1;
    const kept = here.slice(0, Math.max(0, here.length - climbs));
    return kept.length > 0 ? `crate::${kept.join("::")}::` : "crate::";
  });
}

// Files whose parent declares them as `#[cfg(test)] mod name;`. They compile only for tests, so
// every content rule must treat them exactly as it treats an inline `#[cfg(test)] mod tests { … }`
// — which `stripCfgTestItems` removes outright. Without this a fixture that builds real
// repositories reads as production code starting Git processes.
function testOnlyModules(files) {
  const out = new Set();
  for (const file of files) {
    const text = stripRustComments(fs.readFileSync(file, "utf8"));
    const dir = path.dirname(file);
    const declaration = /#\[cfg\(test\)\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+([a-z_][a-z0-9_]*)\s*;/g;
    for (const match of text.matchAll(declaration)) {
      out.add(path.join(dir, `${match[1]}.rs`));
      out.add(path.join(dir, match[1], "mod.rs"));
    }
  }
  return out;
}

function checkRust() {
  const coreFiles = filesUnder(coreRoot, (file) => file.endsWith(".rs"));
  const hostFilesForScan = filesUnder(hostRoot, (file) => file.endsWith(".rs"));
  const rulesFiles = filesUnder(rulesRoot, (file) => file.endsWith(".rs"));
  const clientFiles = filesUnder(clientRoot, (file) => file.endsWith(".rs"));
  const adapterFiles = filesUnder(adaptersRoot, (file) => file.endsWith(".rs"));
  const testOnly = testOnlyModules([
    ...coreFiles,
    ...hostFilesForScan,
    ...rulesFiles,
    ...clientFiles,
    ...adapterFiles,
  ]);
  const allowedCoreRoots = new Set([
    "application",
    "contract",
    "domain",
    "features",
    "git",
    "interfaces",
    "support",
  ]);
  for (const file of coreFiles) {
    const rel = relative(coreRoot, file);
    const relParts = rel.split("/");
    if (
      (relParts.length === 1 && !["lib.rs", "main.rs"].includes(rel)) ||
      (relParts.length > 1 && !allowedCoreRoots.has(relParts[0]))
    ) {
      fail(`unknown core owner root: core/src/${rel}`);
    }
    const text = fs.readFileSync(file, "utf8");
    const production = testOnly.has(file)
      ? ""
      : absolutizeRustPaths(stripRustComments(stripCfgTestItems(text)), moduleSegments(rel));
    const rootLayer = rel.split("/")[0].replace(/\.rs$/, "");
    const forbiddenByLayer = {
      support: ["git", "domain", "features", "application", "interfaces", "contract"],
      git: ["support", "domain", "features", "application", "interfaces", "contract"],
      domain: ["git", "features", "application", "interfaces", "contract"],
      features: ["application", "interfaces", "contract"],
      application: ["git", "interfaces", "contract"],
    };
    for (const target of forbiddenByLayer[rootLayer] ?? []) {
      if (new RegExp(`crate::${target}(?:::|\\b)`).test(production)) {
        fail(`core dependency points outward: core/src/${rel} -> ${target}`);
      }
    }
    if (rel.startsWith("application/") && /crate::interfaces(?:::|\b)/.test(production)) {
      fail(`core application depends on an interface: core/src/${rel}`);
    }
    if (rel.startsWith("application/execution/") && /crate::features(?:::|\b)/.test(production)) {
      fail(`generic core execution owns a feature use case: core/src/${rel}`);
    }
    if (rel.startsWith("application/presentation/") && /crate::features(?:::|\b)/.test(production)) {
      fail(`core presentation owns a feature workflow: core/src/${rel}`);
    }
    if (
      rel.startsWith("application/presentation/") &&
      /crate::application::(?:execution|targeting|use_cases)(?:::|\b)/.test(production)
    ) {
      fail(`core presentation owns application orchestration: core/src/${rel}`);
    }
    if (
      rel.startsWith("application/presentation/") &&
      /crate::support::notify(?:::|\b)/.test(production)
    ) {
      fail(`core presentation owns notification policy: core/src/${rel}`);
    }
    const feature = rel.match(/^features\/([^/]+)\//)?.[1];
    if (feature) {
      const siblingPattern = /crate::features::([a-zA-Z0-9_]+)(?:::|\b)/g;
      for (const match of production.matchAll(siblingPattern)) {
        if (match[1] !== feature) {
          fail(`sibling core feature dependency: core/src/${rel} -> features/${match[1]}`);
        }
      }
    }
    if (
      /(?:^|\/)model(?:\/|\.rs$)/.test(rel) &&
      /crate::git(?:::|\b)/.test(production)
    ) {
      fail(`core model performs Git I/O: core/src/${rel}`);
    }
    if (
      /(?:^|\/)model(?:\/|\.rs$)/.test(rel) &&
      /(?:std::(?:env|fs|io|net|process)(?:::|\b)|use\s+std::\{[^}]*\b(?:env|fs|io|net|process)\b|crate::support::(?:lock|log|notify|path|pool|time)(?:::|\b))/.test(
        production,
      )
    ) {
      fail(`core model owns runtime I/O or environment policy: core/src/${rel}`);
    }
    const query = rel.match(/^features\/([^/]+)\/query(?:\/|\.rs$)/);
    if (query && new RegExp(`crate::features::${query[1]}::command(?:::|\\b)`).test(production)) {
      fail(`feature query depends on its command side: core/src/${rel}`);
    }
    if (
      /(?:std::process::)?Command::new\(\s*"git"\s*\)/.test(production) &&
      rel !== "git/command.rs"
    ) {
      fail(`production Git process starts outside core/src/git: core/src/${rel}`);
    }
    // The library's named list is the one re-export the engine has: without it the modules
    // themselves would have to be public. It names items one by one, and the modules stay private.
    if (rel === "lib.rs") {
      for (const statement of production.match(/^\s*pub\s+use\s+[^;]+;/gm) ?? []) {
        if (/\*/.test(statement)) {
          fail(`core library re-exports a whole module: ${statement.trim()}`);
        }
      }
      if (/^\s*pub(?:\([^)]*\))?\s+mod\s+/m.test(production)) {
        fail("core library makes a module public: core/src/lib.rs");
      }
    } else if (/^\s*pub\s+use\s+/m.test(production)) {
      fail(`Rust aggregation re-export is forbidden: core/src/${rel}`);
    }
    if (
      rel === "main.rs" &&
      production.replace(/\s+/g, " ").trim() !== "fn main() { gitdash_core::run() }"
    ) {
      fail("core main.rs does more than call gitdash_core::run: core/src/main.rs");
    }
    if (!["lib.rs", "main.rs"].includes(rel) && /\bcrate::run\s*\(/.test(production)) {
      fail(`only main.rs runs the engine: core/src/${rel}`);
    }
    if (/\binclude!\s*\(/.test(production)) {
      fail(`Rust include! is forbidden: core/src/${rel}`);
    }
  }

  const productionText = (file, rel) =>
    testOnly.has(file)
      ? ""
      : absolutizeRustPaths(
          stripRustComments(stripCfgTestItems(fs.readFileSync(file, "utf8"))),
          moduleSegments(rel),
        );
  const sharedFrameworks = /\b(?:tauri|tauri_[a-z_]+|specta_typescript)::/;
  const runsTheEngine = /\bgitdash_core::(?:\{[^}]*\b)?run\b/;
  const checkCommon = (label, rel, text, allowedReexport) => {
    const publicReexports = text.match(/^\s*pub\s+use\s+[^;]+;/gm) ?? [];
    if (publicReexports.some((statement) => statement.trim() !== allowedReexport)) {
      fail(`Rust aggregation re-export is forbidden: ${label}/${rel}`);
    }
    // A file pasted into another module gets that module's imports, which is how a test-only
    // import block ends up in a production header. Every module here uses `mod name;` instead.
    if (/\binclude!\s*\(/.test(text)) {
      fail(`Rust include! is forbidden: ${label}/${rel}`);
    }
    if (runsTheEngine.test(text)) {
      fail(`only core/src/main.rs runs the engine in-process: ${label}/${rel}`);
    }
  };

  // These only mark a field for the TypeScript export.
  const markers = /\bspecta_typescript::(?:(?:Number|Unknown)\b|\{\s*(?:(?:Number|Unknown)[,\s]*)+\})/g;

  // shared/rules decides. The same values must give the same answer on every machine, so there is
  // nothing here to read, to wait for or to remember.
  const rulesImpure =
    /(?:\bstd::(?:cell|env|fs|io|net|process|sync|thread|time)(?:::|\b)|\buse\s+std::\{[^}]*\b(?:cell|env|fs|io|net|process|sync|thread|time)\b|\bthread_local!|\basync\s+fn\b)/;
  for (const file of rulesFiles) {
    const rel = relative(rulesRoot, file);
    const text = productionText(file, rel);
    const exported = text.replace(markers, "");
    if (sharedFrameworks.test(exported) || rulesImpure.test(text)) {
      fail(`rule depends on something besides its inputs: shared/rules/src/${rel}`);
    }
    checkCommon("shared/rules/src", rel, text, null);
  }

  // shared/client remembers and coordinates. It reaches the world only through its ports, so
  // the compiler-visible dependency on adapters is absent and these are the remaining doors.
  // `api` is the only one a shell may use besides `ports`; the compiler holds that, because the
  // others are private. What each of them may reach inside the crate is held here.
  const clientReaches = {
    api: ["api", "dialogs", "engine", "features", "operations", "ports", "settings", "store", "window"],
    dialogs: ["api", "dialogs", "store"],
    engine: ["api", "engine", "ports", "store"],
    features: ["api", "dialogs", "engine", "features", "operations", "ports", "settings", "store"],
    operations: ["api", "engine", "operations", "ports", "store"],
    ports: ["ports"],
    settings: ["api", "ports", "settings", "store"],
    store: ["api", "ports", "store"],
    window: ["api", "dialogs", "features", "operations", "ports", "settings", "store", "window"],
  };
  const clientRoots = new Set(Object.keys(clientReaches));
  // Which feature owns each field of the state: the one that defines the field's type.
  const featureTypes = new Map(
    filesUnder(path.join(clientRoot, "features"), (file) => file.endsWith(".rs")).flatMap((file) =>
      [...fs.readFileSync(file, "utf8").matchAll(/\bstruct\s+([A-Z][A-Za-z0-9_]*)/g)].map(
        (match) => [match[1], relative(path.join(clientRoot, "features"), file).split("/")[0]],
      ),
    ),
  );
  const featureOfState = Object.fromEntries(
    [
      ...fs
        .readFileSync(path.join(clientRoot, "store/state.rs"), "utf8")
        .matchAll(/pub\(crate\)\s+([a-z_]+):\s*([A-Z][A-Za-z0-9_]*),/g),
    ].flatMap(([, field, type]) => (featureTypes.has(type) ? [[field, featureTypes.get(type)]] : [])),
  );
  // Between them they name every owner: the state has one field for each, the router passes each
  // intent to the one that owns it, and what is derived is worked out from all of them.
  const clientOwnerFiles = new Set(["store/derived.rs", "store/router.rs", "store/state.rs"]);
  // Every file of `api` holds wire types but these two, which hold the entry points.
  const clientEntryPoints = new Set(["intent"]);
  const clientGateFile = "operations/gate.rs";
  // The store is a thread and its workers are threads. Nothing else in the crate may start one.
  const clientThreadFiles = new Set(["store/mod.rs", "store/workers.rs"]);
  // `std::env::consts` is the compile target, not the process environment.
  const clientOutsideWorld =
    /(?:\bstd::(?:env(?!::consts\b)|fs|net|process|thread)(?:::|\b)|\buse\s+std::\{[^}]*\b(?:env|fs|net|process|thread)\b|\b(?:reqwest|notify|portable_pty|cap_std|cap_fs_ext)::|\bgitdash_(?:adapters|app_lib)\b)/;
  for (const file of clientFiles) {
    const rel = relative(clientRoot, file);
    const relParts = rel.split("/");
    if (
      (relParts.length === 1 && rel !== "lib.rs") ||
      (relParts.length > 1 && !clientRoots.has(relParts[0]))
    ) {
      fail(`unknown client owner root: shared/client/src/${rel}`);
    }
    const text = productionText(file, rel);
    const reaching = clientThreadFiles.has(rel)
      ? text.replace(/\bstd::(?:thread\b|process::abort\b)/g, "")
      : text;
    const exported = reaching.replace(markers, "");
    if (sharedFrameworks.test(exported) || clientOutsideWorld.test(reaching)) {
      fail(`client reaches the outside world or points outward: shared/client/src/${rel}`);
    }
    const reaches = clientReaches[relParts[0]] ?? [];
    for (const match of text.matchAll(/\bcrate::([a-z_]+)(?:::([A-Za-z_]+))?/g)) {
      const [, root, item] = match;
      if (!reaches.includes(root) && !clientOwnerFiles.has(rel)) {
        fail(`client ${relParts[0]} may not use ${root}: shared/client/src/${rel}`);
      }
      // The api's types are shared inside the crate. Its entry points are for shells.
      const entryPoint = !item || /^[A-Z]/.test(item) || clientEntryPoints.has(item);
      if (root === "api" && relParts[0] !== "api" && entryPoint) {
        fail(`client calls its own entry points: shared/client/src/${rel} -> ${match[0]}`);
      }
    }
    if (rel !== clientGateFile && /\bengine::(?:run\b|\{[^}]*\brun\b)/.test(text)) {
      fail(`only the gate runs the engine: shared/client/src/${rel}`);
    }
    const feature = rel.match(/^features\/([^/]+)\//)?.[1];
    if (feature) {
      for (const match of text.matchAll(/crate::features::([a-zA-Z0-9_]+)(?:::|\b)/g)) {
        // Every other feature works on the repositories the catalog holds, so it is the one that
        // the others may call. It calls none of them.
        if (match[1] !== feature && match[1] !== "repository_catalog") {
          fail(`client feature calls another feature: shared/client/src/${rel} -> ${match[1]}`);
        }
      }
      // Reading another feature's state is calling it by another name.
      for (const match of text.matchAll(/\bstate\s*\.\s*([a-z_]+)\b/g)) {
        const owner = featureOfState[match[1]];
        if (owner && owner !== feature && owner !== "repository_catalog") {
          fail(`client feature reads another feature's state: shared/client/src/${rel} -> ${owner}`);
        }
      }
    }
    checkCommon("shared/client/src", rel, text, null);
  }

  // shared/adapters implements the client's ports and knows nothing else of it.
  for (const file of adapterFiles) {
    const rel = relative(adaptersRoot, file);
    const text = productionText(file, rel);
    if (sharedFrameworks.test(text) || /\bgitdash_app_lib\b/.test(text)) {
      fail(`adapter depends on a shell: shared/adapters/src/${rel}`);
    }
    for (const match of text.matchAll(/\bgitdash_client::([a-zA-Z0-9_:]+)/g)) {
      const used = `gitdash_client::${match[1]}`;
      if (!used.startsWith("gitdash_client::ports::")) {
        fail(`adapter uses the client beyond its ports: shared/adapters/src/${rel} -> ${used}`);
      }
    }
    if (/\bgitdash_client::\{/.test(text)) {
      fail(`adapter imports the client root: shared/adapters/src/${rel}`);
    }
    if (rel.startsWith("platform/")) {
      const reached = [...text.matchAll(/\bcrate::([a-z_]+)/g)].map((match) => match[1]);
      if (reached.some((name) => name !== "platform") || /\bgitdash_client::/.test(text)) {
        fail(`adapter platform policy depends on a GitDash capability: shared/adapters/src/${rel}`);
      }
    }
    checkCommon("shared/adapters/src", rel, text, null);
  }

  // The Tauri shell connects: bootstrap assembles, ipc translates, adapters/tauri implements
  // the ports only Tauri can.
  const allowedHostRoots = new Set(["adapters", "bootstrap", "ipc"]);
  const forbiddenIpc = /\b(?:std::process|reqwest|notify|portable_pty)::/;
  for (const file of hostFilesForScan) {
    const rel = relative(hostRoot, file);
    const relParts = rel.split("/");
    if (
      (relParts.length === 1 && !["lib.rs", "main.rs"].includes(rel)) ||
      (relParts.length > 1 && !allowedHostRoots.has(relParts[0])) ||
      (relParts[0] === "adapters" && relParts.length > 2 && relParts[1] !== "tauri")
    ) {
      fail(`unknown native-host owner root: app/src-tauri/src/${rel}`);
    }
    const text = productionText(file, rel);
    if (!rel.startsWith("bootstrap/") && /\bgitdash_adapters\b/.test(text)) {
      fail(`only bootstrap names a concrete adapter: app/src-tauri/src/${rel}`);
    }
    if (rel.startsWith("ipc/") && forbiddenIpc.test(text)) {
      fail(`host IPC leaks a process/adapter dependency: app/src-tauri/src/${rel}`);
    }
    if (rel.startsWith("ipc/") && /crate::(?:adapters|bootstrap)(?:::|\b)/.test(text)) {
      fail(`host IPC points to a concrete outer layer: app/src-tauri/src/${rel}`);
    }
    checkCommon(
      "app/src-tauri/src",
      rel,
      text,
      rel === "lib.rs" ? "pub use ipc::export_bindings;" : null,
    );
  }

  // The compiler enforces these edges through the manifests; the check names them so a new
  // dependency that crosses one fails here with the rule rather than later with a link error.
  const manifestDependencies = (manifest) => {
    const text = fs.readFileSync(path.join(root, manifest), "utf8");
    const names = new Set();
    let inDependencies = false;
    for (const line of text.split(/\r?\n/)) {
      const section = line.match(/^\s*\[([^\]]+)\]/);
      if (section) {
        inDependencies = /(?:^|\.)(?:dependencies|build-dependencies)$/.test(section[1]);
        continue;
      }
      const name = inDependencies && line.match(/^\s*([A-Za-z0-9_-]+)\s*(?:\.|=)/);
      if (name) names.add(name[1]);
    }
    return names;
  };
  const manifestRules = [
    [
      "shared/rules/Cargo.toml",
      /^(?!(?:gitdash_core|icu_normalizer|serde|serde_json|specta|specta-typescript|uniffi)$)/,
    ],
    [
      "shared/client/Cargo.toml",
      /^(?:gitdash-adapters|gitdash-app|tauri.*|reqwest|notify|portable-pty|cap-std|cap-fs-ext)$/,
    ],
    ["shared/adapters/Cargo.toml", /^(?:gitdash-app|tauri.*)$/],
  ];
  for (const [manifest, forbidden] of manifestRules) {
    for (const name of manifestDependencies(manifest)) {
      if (forbidden.test(name)) fail(`${manifest} depends outward on ${name}`);
    }
  }
}

// Swift source with comments blanked and every string literal listed. Interpolations are
// skipped, so `"Summon with \(keys)"` reads as `Summon with `.
function swiftSource(file, text = fs.readFileSync(file, "utf8")) {
  const literals = [];
  let code = "";
  let i = 0;
  while (i < text.length) {
    if (text.startsWith("//", i)) {
      const end = text.indexOf("\n", i);
      i = end === -1 ? text.length : end;
      continue;
    }
    if (text.startsWith("/*", i)) {
      const end = text.indexOf("*/", i + 2);
      i = end === -1 ? text.length : end + 2;
      continue;
    }
    if (text[i] === '"') {
      const triple = text.startsWith('"""', i);
      const quote = triple ? '"""' : '"';
      const start = i;
      let j = i + quote.length;
      let literal = "";
      while (j < text.length && !text.startsWith(quote, j)) {
        if (text[j] === "\\" && text[j + 1] === "(") {
          let depth = 1;
          j += 2;
          while (j < text.length && depth > 0) {
            if (text[j] === "(") depth += 1;
            else if (text[j] === ")") depth -= 1;
            j += 1;
          }
          literal += " ";
          continue;
        }
        if (text[j] === "\\") {
          literal += text[j + 1] === "n" ? "\n" : (text[j + 1] ?? "");
          j += 2;
          continue;
        }
        literal += text[j];
        j += 1;
      }
      j += quote.length;
      const line = text.slice(0, start).split("\n").length;
      literals.push({ text: literal, line, offset: code.length });
      code += '""'.padEnd(j - start, " ");
      i = j;
      continue;
    }
    code += text[i];
    i += 1;
  }
  return { code, literals };
}

const macRoot = path.join(root, "mac");
const macViewRoots = ["App", "Features", "Shared"].map((name) => path.join(macRoot, name));
const macCacheRoot = path.join(macRoot, "Client/Sources/ClientCache");
const macBindingRoot = path.join(macRoot, "Client/Sources/Binding");
const isSwift = (file) => file.endsWith(".swift");

// What UniFFI generated: the enums every switch must cover, and the functions and classes that
// reach Rust, which only the cache package may call.
function generatedSwift() {
  const enumCases = new Set();
  const reachRust = new Set(["GitDashFFI"]);
  for (const file of filesUnder(macBindingRoot, isSwift)) {
    const { code } = swiftSource(file);
    for (const block of code.matchAll(/^public enum \w+[^{]*\{([\s\S]*?)^\}/gm)) {
      for (const match of block[1].matchAll(/^\s*case\s+(\w+)/gm)) enumCases.add(match[1]);
    }
    // Records and enums are data any view may hold. What reaches Rust is a free function, or a
    // class or protocol, declared outside every brace.
    let depth = 0;
    for (const line of code.split("\n")) {
      const declared = depth === 0 && line.match(/^(?:public|open) (func|class|protocol) (\w+)/);
      if (declared) reachRust.add(declared[2]);
      for (const character of line) {
        if (character === "{") depth += 1;
        else if (character === "}") depth -= 1;
      }
    }
  }
  return { enumCases, reachRust };
}

// The body of each `switch` in Swift source with comments and strings blanked, by brace depth.
function swiftSwitches(code) {
  const switches = [];
  for (const match of code.matchAll(/\bswitch\b[^{]*\{/g)) {
    let depth = 1;
    let i = match.index + match[0].length;
    const start = i;
    while (i < code.length && depth > 0) {
      if (code[i] === "{") depth += 1;
      else if (code[i] === "}") depth -= 1;
      i += 1;
    }
    const body = code.slice(start, i - 1);
    // Only this switch's own cases: nested braces are blanked.
    let own = "";
    let level = 0;
    for (const character of body) {
      if (character === "{") level += 1;
      if (level === 0) own += character;
      if (character === "}") level -= 1;
    }
    switches.push({ own, line: code.slice(0, match.index).split("\n").length });
  }
  return switches;
}

function checkMac() {
  if (!fs.existsSync(macRoot)) return;
  const { enumCases, reachRust } = generatedSwift();
  const viewFiles = macViewRoots.flatMap((directory) => filesUnder(directory, isSwift));
  const cacheFiles = filesUnder(macCacheRoot, isSwift);
  const otherApp = /\b(?:Tauri|React|TypeScript|WebView|Windows app)\b/i;

  for (const file of [...viewFiles, ...cacheFiles]) {
    const rel = relative(root, file);
    const { code, literals } = swiftSource(file);
    const raw = fs.readFileSync(file, "utf8");

    // Every case of a generated enum is handled by name, so a new one stops the build.
    for (const { own, line } of swiftSwitches(code)) {
      const labels = [...own.matchAll(/\bcase\s+\.(\w+)/g)].map((match) => match[1]);
      if (!labels.some((label) => enumCases.has(label))) continue;
      if (/\bdefault\s*:/.test(own)) {
        fail(`${rel}:${line} has a default case in a switch over a generated enum`);
      }
    }

    // Each interface is written as if it were the only one.
    const named = raw.split("\n").findIndex((line) => otherApp.test(line));
    if (named !== -1) fail(`${rel}:${named + 1} names the other interface`);

    if (cacheFiles.includes(file)) continue;

    // Sentences come from Rust. A label of up to three words may stay in a view.
    for (const { text, line } of literals) {
      const words = text.trim().split(/\s+/).filter(Boolean);
      if (words.length > 3) fail(`${rel}:${line} holds a literal sentence: "${text.trim()}"`);
    }

    // Only the cache package talks to the client; views read its models and send intents.
    for (const name of reachRust) {
      const call = new RegExp(`(?<![.\\w])${name}\\b`);
      const at = code.split("\n").findIndex((line) => call.test(line));
      if (at !== -1) fail(`${rel}:${at + 1} reaches Rust through ${name}`);
    }
  }

  const isAppSource = (file) => /\.[cm]?[jt]sx?$/.test(file) && !isTestFile(file);
  const appFiles = filesUnder(appRoot, isAppSource);
  for (const file of appFiles) {
    const lines = fs.readFileSync(file, "utf8").split("\n");
    const at = lines.findIndex((line) => /\bSwiftUI\b/.test(line));
    if (at !== -1) fail(`${relative(root, file)}:${at + 1} names the other interface`);
  }
}

// The surface ledger: every surface either exists in each interface, or says why it does not.
// Each entry needs a binding in the Windows model or renderer and an actual Swift binding.
// One marked `pending` for the Mac must not be named yet, and one marked `disabled` is named but
// cannot be used until the package its reason gives. A release build (`--release`) of either app
// refuses while anything is pending, so that a feature cannot ship on one platform alone.
function checkLedger({ release }) {
  const ledgerFile = path.join(root, "shared/client/surfaces.json");
  const ledger = JSON.parse(fs.readFileSync(ledgerFile, "utf8"));
  const ids = new Set();
  const prefixes = new Set();
  for (const group of ledger.groups) {
    for (const surface of group.surfaces) {
      if (ids.has(surface.id)) fail(`surfaces.json lists ${surface.id} twice`);
      ids.add(surface.id);
      prefixes.add(surface.id.split(".")[0]);
    }
  }

  checkSwiftExamples((text) => swiftSource("", text));
  const files = macViewRoots.flatMap((directory) => filesUnder(directory, isSwift));
  const sources = new Map(files.map((file) => [path.basename(file), swiftSource(file)]));
  const named = new Map();
  for (const file of files) {
    for (const { text, line } of swiftBindings(path.basename(file), sources)) {
      if (!/^[a-z][a-z0-9-]*(?:\.[a-z0-9-]+)+$/.test(text)) continue;
      if (!prefixes.has(text.split(".")[0])) continue;
      if (!ids.has(text)) {
        fail(`${relative(root, file)}:${line} names ${text}, which surfaces.json lacks`);
      }
      if (!named.has(text)) named.set(text, `${relative(root, file)}:${line}`);
    }
  }

  checkWindowsExamples(ts);
  const anchors = JSON.parse(fs.readFileSync(path.join(scriptDir, "windows-surfaces.json"), "utf8"));
  const owners = new Map();
  const questions = new Set();
  for (const file of ["features", "window"].flatMap((area) =>
    filesUnder(path.join(clientRoot, area), (name) => name.endsWith(".rs") && !name.endsWith("tests.rs")))) {
    const code = stripRustComments(fs.readFileSync(file, "utf8"));
    for (const [, kind] of code.matchAll(/\bDialogKind::(\w+)\b/g)) questions.add(kind);
  }
  const ownerOf = (source) => {
    if (!owners.has(source)) {
      const web = webOwners.get(source);
      if (web) owners.set(source, windowsEvidence(ts, web));
      else if (source.endsWith(".rs")) owners.set(source, rustEvidence(fs.readFileSync(path.join(root, source), "utf8")));
    }
    return owners.get(source);
  };
  const discard = ownerOf("shared/rules/src/working_tree/discard.rs");
  const destructive = {
    "changes.discard.omit": 'review_dialog#action("Discard without recovery", true)',
    "changes.discard.create": 'review_dialog#action("Create recovery and discard", true)',
    "changes.discard.forget-confirm": 'drop_review_dialog#action("Forget recovery", true)',
  };
  const dialogs = ownerOf("app/src/pages/repository-dashboard/ui/DashboardDialogs.tsx");
  const macBuilt = fs.existsSync(macRoot);
  for (const group of ledger.groups) {
    for (const surface of group.surfaces) {
      const { id, platforms } = surface;
      const mac = surface.mac ?? null;
      if (mac !== null && !["pending", "disabled"].includes(mac.state)) {
        fail(`surfaces.json ${id} has a Mac state other than pending or disabled`);
      }
      if (mac !== null && !mac.reason) fail(`surfaces.json ${id} is ${mac.state} without a reason`);
      if (platforms.includes("windows")) {
        const source = surface.source.split(":")[0];
        if (!fs.existsSync(path.join(root, source))) {
          fail(`Missing Windows source ${source}`);
        } else {
          const anchor = anchors[id];
          const evidence = ownerOf(source);
          const found = anchor?.startsWith("@")
            ? dialogs?.has("answerDialog+ConfirmDialog+PromptDialog") && questions.has(anchor.slice(1))
            : anchor && evidence?.has(anchor, id);
          if (!found || (destructive[id] && !discard.has(destructive[id]))) {
            fail(`Windows binding missing for ${id} in ${source} (${anchor})`);
          }
          delete anchors[id];
        }
      }
      if (!platforms.includes("mac")) continue;
      if (release && mac?.state === "pending") {
        fail(`surfaces.json ${id} is pending on the Mac (${mac.reason}); a release build needs both apps complete`);
      }
      if (!macBuilt) continue;
      const drawn = named.get(id);
      if (mac?.state === "pending" && drawn) {
        fail(`${drawn} draws ${id}, which surfaces.json still marks pending for the Mac`);
      }
      if (mac?.state !== "pending" && !drawn) {
        fail(`surfaces.json ${id} is not drawn on the Mac; draw it or mark it pending with a reason`);
      }
    }
  }
  for (const id of Object.keys(anchors)) fail("Unknown Windows binding " + id);
}

checkTypeScript();
checkRust();
checkMac();
checkLedger({ release: process.argv.includes("--release") });

if (failures.length > 0) {
  console.error(`Architecture check failed (${failures.length}):`);
  for (const message of failures) console.error(`- ${message}`);
  process.exit(1);
}

console.log("Architecture check passed.");
