// What is wrong with the page as it is shown: one line per problem.
const problems = [];

const describe = (node) => {
    const id = node.dataset.testid ? `[${node.dataset.testid}]` : "";
    const text = (node.textContent || "").trim().replace(/\s+/g, " ").slice(0, 30);
    return `<${node.localName}>${id} ${JSON.stringify(text)}`;
};
const shown = (node) => node.checkVisibility({ visibilityProperty: true });
const textOf = (ids) =>
    ids.split(/\s+/).map((id) => document.getElementById(id)?.textContent ?? "").join(" ");

// Sideways scrolling: name what sticks out, unless its container scrolls or cuts it.
const width = document.documentElement.clientWidth;
if (document.documentElement.scrollWidth > width) {
    const contained = (node) => {
        for (let up = node.parentElement; up && up !== document.body; up = up.parentElement) {
            if (getComputedStyle(up).overflowX !== "visible") {
                return true;
            }
        }
        return false;
    };
    const wide = [...document.body.querySelectorAll("*")].filter((node) => {
        const box = node.getBoundingClientRect();
        return box.width > 0 && box.right > width + 1 && shown(node) && !contained(node);
    });
    const innermost = wide.filter((node) => !wide.some((other) => other !== node && node.contains(other)));
    problems.push(`the page scrolls sideways: ${innermost.slice(0, 5).map(describe).join(", ")}`);
}

// Every control says what it is, without counting on its placeholder.
const controls = "button, a[href], input:not([type=hidden]), select, textarea, summary, [role=button]";
for (const node of document.querySelectorAll(controls)) {
    if (!shown(node)) {
        continue;
    }
    const field = node.matches("input, select, textarea");
    const names = [
        node.getAttribute("aria-label"),
        textOf(node.getAttribute("aria-labelledby") ?? ""),
        node.getAttribute("title"),
        ...[...(node.labels ?? [])].map((label) => label.textContent),
        field ? "" : node.textContent,
        ...[...node.querySelectorAll("img[alt]")].map((image) => image.alt),
    ];
    if (!names.some((name) => name?.trim())) {
        problems.push(`no name: ${describe(node)} ${node.outerHTML.slice(0, 120)}`);
    }
}

for (const image of document.querySelectorAll("img:not([alt])")) {
    problems.push(`no text for a picture: ${image.src}`);
}

// Ids are unique, and what points at one finds it.
const ids = [...document.querySelectorAll("[id]")].map((node) => node.id);
for (const id of new Set(ids.filter((id, place) => ids.indexOf(id) !== place))) {
    problems.push(`the id ${id} is used twice`);
}
for (const name of ["for", "list", "aria-labelledby", "aria-describedby"]) {
    for (const node of document.querySelectorAll(`[${name}]`)) {
        for (const id of node.getAttribute(name).split(/\s+/).filter(Boolean)) {
            if (!document.getElementById(id)) {
                problems.push(`${name} names ${id}, which is missing: ${describe(node)}`);
            }
        }
    }
}

return problems;
