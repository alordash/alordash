import mermaid from "mermaid";

const diagrams = [...document.querySelectorAll<HTMLElement>("pre.mermaid")];
const sources = diagrams.map((diagram) => diagram.textContent ?? "");

type Palette = {
    clusterBkg: string;
    mainBkg: string;
    edgeLabelBackground: string;
    border: string;
    labelBorder: string;
    text: string;
    line: string;
};

const lightPalette: Palette = {
    clusterBkg: "#fcfcfc",
    mainBkg: "#eeeeee",
    edgeLabelBackground: "#ffffff",
    border: "#8c959f",
    labelBorder: "#777",
    text: "#1f2328",
    line: "#656d76",
};

const darkPalette: Palette = {
    clusterBkg: "#161b22",
    mainBkg: "#2d333b",
    edgeLabelBackground: "#30363d",
    border: "#6e7681",
    labelBorder: "#8b949e",
    text: "#e6edf3",
    line: "#8b949e",
};

async function renderDiagrams() {
    const dark = document.documentElement.classList.contains("dark");
    const palette = dark ? darkPalette : lightPalette;
    mermaid.initialize({
        startOnLoad: false,
        layout: "dagre",
        theme: "base",
        themeVariables: {
            fontFamily: "system-ui, sans-serif",
            fontSize: "17px",
            darkMode: dark,
            background: dark ? "#0d1117" : "#ffffff",
            useGradient: false,
            dropShadow: "none",
            clusterBkg: palette.clusterBkg,
            mainBkg: palette.mainBkg,
            edgeLabelBackground: palette.edgeLabelBackground,
            clusterBorder: palette.border,
            nodeBorder: palette.border,
            titleColor: palette.text,
            nodeTextColor: palette.text,
            primaryTextColor: palette.text,
            textColor: palette.text,
            lineColor: palette.line,
            arrowheadColor: palette.line,
        },
        flowchart: { useMaxWidth: false },
        themeCSS: `
            foreignObject:has(.labelBkg) { overflow: visible; }
            .edgeLabel p {
                margin: -2px -5px;
                padding: 1px 4px;
                border: 1px solid ${palette.labelBorder};
                border-radius: 4px;
            }
            [data-look="neo"].cluster rect { stroke: ${palette.border}; }
        `,
    });
    diagrams.forEach((diagram, i) => {
        diagram.removeAttribute("data-processed");
        diagram.textContent = sources[i];
    });
    await mermaid.run({ nodes: diagrams });
    for (const diagram of diagrams) {
        redrawEdgesWithDuplicatePoints(diagram);
        scaleDiagram(diagram);
    }
}

const diagramScale = 1.1;

function scaleDiagram(diagram: HTMLElement) {
    const svg = diagram.querySelector("svg");
    if (!svg) return;
    for (const attribute of ["width", "height"]) {
        const size = parseFloat(svg.getAttribute(attribute) ?? "");
        if (size) svg.setAttribute(attribute, String(size * diagramScale));
    }
}

type Point = { x: number; y: number };

const arrowHeadLength = 4;

function redrawEdgesWithDuplicatePoints(diagram: HTMLElement) {
    for (const path of diagram.querySelectorAll<SVGPathElement>("path[data-points]")) {
        if (path.hasAttribute("marker-start")) continue;
        const points: Point[] = JSON.parse(atob(path.dataset.points!));
        const kept = points.filter(
            (point, i) => i === 0 || distance(point, points[i - 1]) > 0.5,
        );
        if (kept.length === points.length || kept.length < 2) continue;
        if (path.getAttribute("marker-end")?.includes("pointEnd")) {
            const last = kept[kept.length - 1];
            const previous = kept[kept.length - 2];
            const scale = arrowHeadLength / distance(last, previous);
            kept[kept.length - 1] = {
                x: last.x - (last.x - previous.x) * scale,
                y: last.y - (last.y - previous.y) * scale,
            };
        }
        path.setAttribute("d", "M" + kept.map((p) => `${p.x},${p.y}`).join("L"));
    }
}

function distance(a: Point, b: Point) {
    return Math.hypot(a.x - b.x, a.y - b.y);
}

let rendering = renderDiagrams();

new MutationObserver(() => {
    rendering = rendering.then(renderDiagrams, renderDiagrams);
}).observe(document.documentElement, {
    attributes: true,
    attributeFilter: ["class"],
});
