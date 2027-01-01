// =====================================================
// Features Module (Analysis, Jobs, Critical Issues, Hotspots)
// =====================================================

import { state, setSelectedNode } from './state.js';
import { t } from './i18n.js';
import { highlightDependencyPath, focusOnNode, clearHighlights } from './coupling-graph-2d.js';
import { focusLink3d, focusNode3d } from './coupling-graph-3d.js';
import { showFocusedIssueDetails, showNodeDetails, showBlastRadius, clearBlastRadius, clearDetails } from './ui-controls.js';
import { escapeHtml } from './utils.js';

// =====================================================
// Critical Issues Panel
// =====================================================

export function populateCriticalIssues() {
    const container = document.getElementById('critical-issues-list');
    const countBadge = document.getElementById('critical-count');
    if (!container || !state.graphData) return;

    const findings = (state.graphData.issues || []).filter(issue =>
        issue.severity === 'High' || issue.severity === 'Critical'
    );
    if (countBadge) {
        countBadge.textContent = findings.length;
        countBadge.style.display = findings.length ? 'inline-block' : 'none';
    }
    if (!findings.length) {
        container.innerHTML = `<p class="no-data">${t('no_issues')}</p>`;
        return;
    }
    const visible = findings.slice(0, 5);
    container.innerHTML = visible.map(issue => `
        <button type="button" class="critical-issue-item critical" data-issue-id="${escapeHtml(issue.id)}">
            <strong>${escapeHtml(issue.source)} → ${escapeHtml(issue.target)}</strong>
            <span>${escapeHtml(issue.description)}</span>
        </button>
    `).join('');
    container.querySelectorAll('[data-issue-id]').forEach(button => {
        button.addEventListener('click', () => focusIssue(visible.find(issue => issue.id === button.dataset.issueId)));
    });
}

// =====================================================
// Hotspots Panel
// =====================================================

export function populateHotspots() {
    const container = document.getElementById('hotspot-list');
    if (!container || !state.graphData) return;

    container.replaceChildren();
    const ja = state.currentLang === 'ja';
    const hotspots = (state.graphData.hotspots || []).slice(0, 5);
    if (!hotspots.length) {
        container.textContent = ja ? 'ホットスポットはありません' : 'No hotspots detected';
        return;
    }
    for (const hotspot of hotspots) {
        const row = document.createElement('div');
        row.className = 'hotspot-item';
        const select = document.createElement('button');
        select.type = 'button';
        select.className = 'hotspot-select';
        const name = document.createElement('strong');
        name.textContent = hotspot.module;
        const stats = document.createElement('span');
        stats.className = 'hotspot-score';
        stats.textContent = `${ja ? '優先度' : 'Priority'} ${hotspot.score} · ${t('issues')} ${hotspot.issues.length}`;
        if (hotspot.in_cycle) stats.textContent += ja ? ' · 循環あり' : ' · Cycle';
        select.append(name, stats);
        select.addEventListener('click', () => {
            const node = state.cy?.getElementById(hotspot.module);
            if (node?.length) selectNodeHandler(node);
        });
        row.append(select);
        if (!state.activeRevision && hotspot.file_path) {
            const trace = document.createElement('button');
            trace.type = 'button';
            trace.className = 'design-button';
            trace.textContent = ja ? '影響をたどる' : 'Trace impact';
            trace.dataset.traceModule = hotspot.module;
            trace.setAttribute('aria-label', `${trace.textContent} · ${hotspot.module}`);
            row.append(trace);
        }
        container.append(row);
    }
}

// =====================================================
// Temporal Coupling Panel
// =====================================================

export function populateTemporalCouplings() {
    const panel = document.getElementById('temporal-coupling-panel');
    const container = document.getElementById('temporal-coupling-list');
    if (!container || !state.graphData) return;

    const temporalData = state.graphData.temporal_couplings || [];
    if (temporalData.length === 0) {
        if (panel) panel.style.display = 'none';
        return;
    }

    if (panel) panel.style.display = '';

    container.innerHTML = temporalData.slice(0, 10).map(tc => {
        const ratio = Math.round(tc.coupling_ratio * 100);
        const marker = tc.is_strong ? '🔴' : '🟡';
        const fileA = tc.file_a.replace(/.*\//, '');
        const fileB = tc.file_b.replace(/.*\//, '');
        return `
            <div class="hotspot-item temporal-item" title="${escapeHtml(tc.file_a)} ↔ ${escapeHtml(tc.file_b)}">
                <div class="hotspot-name">${marker} ${escapeHtml(fileA)} ↔ ${escapeHtml(fileB)}</div>
                <div class="hotspot-stats">
                    <span class="hotspot-score">${tc.co_change_count}x co-changes</span>
                    <span class="hotspot-issues">${ratio}%</span>
                </div>
            </div>
        `;
    }).join('');
}

// =====================================================
// Module Rankings
// =====================================================

export function populateModuleRankings(sortBy = 'connections') {
    const container = document.getElementById('module-rankings');
    if (!container || !state.graphData) return;

    const modules = state.graphData.nodes.map(node => ({
        id: node.id,
        label: node.label,
        connections: (node.metrics?.couplings_out || 0) + (node.metrics?.couplings_in || 0),
        issues: state.graphData.edges.filter(e =>
            (e.source === node.id || e.target === node.id) && e.issue
        ).length,
        health: node.metrics?.balance_score || 0.5
    }));

    modules.sort((a, b) => {
        if (sortBy === 'connections') return b.connections - a.connections;
        if (sortBy === 'issues') return b.issues - a.issues;
        if (sortBy === 'health') return a.health - b.health;
        return 0;
    });

    container.innerHTML = modules.slice(0, 10).map((m, i) => `
        <div class="ranking-item" data-node-id="${m.id}">
            <span class="ranking-position">${i + 1}</span>
            <span class="ranking-name">${escapeHtml(m.label)}</span>
            <span class="ranking-value">${sortBy === 'health' ? (m.health * 100).toFixed(0) + '%' : m[sortBy]}</span>
        </div>
    `).join('');

    container.querySelectorAll('.ranking-item').forEach(item => {
        item.addEventListener('click', () => {
            const nodeId = item.dataset.nodeId;
            const node = state.cy.getElementById(nodeId);
            if (node.length) {
                selectNodeHandler(node);
            }
        });
    });
}

export function setupModuleRankingSorting() {
    const buttons = document.querySelectorAll('.quick-action[data-sort]');
    buttons.forEach(btn => {
        btn.addEventListener('click', () => {
            buttons.forEach(b => b.classList.remove('active'));
            btn.classList.add('active');
            populateModuleRankings(btn.dataset.sort);
        });
    });
}

// =====================================================
// Issue List
// =====================================================

export function populateIssueList() {
    const container = document.getElementById('issue-list');
    if (!container || !state.graphData) return;

    const severityFilter = document.getElementById('issue-severity-filter')?.value || 'all';
    const issues = (state.graphData.issues || [])
        .filter(issue => severityFilter === 'all' || issue.severity === severityFilter)
        .sort((a, b) => getSeverityOrder(a.severity) - getSeverityOrder(b.severity));

    const count = document.getElementById('issue-count');
    if (count) count.textContent = (state.graphData.issues || []).length;

    if (issues.length === 0) {
        container.innerHTML = '<div class="no-data">No issues found</div>';
        return;
    }

    container.innerHTML = issues.map(issue => `
        <div class="issue-item severity-${issue.severity?.toLowerCase()}" data-issue-id="${issue.id}">
            <span class="severity ${issue.severity?.toLowerCase()}"></span>
            <div class="content">
                <div class="issue-header">
                    <span class="type">${formatIssueType(issue.type || issue.issue_type)}</span>
                    <span class="issue-severity">${issue.severity}</span>
                </div>
                <div class="target">${escapeHtml(issue.source)}${issue.target ? ` -> ${escapeHtml(issue.target)}` : ''}</div>
                <div class="issue-desc">${escapeHtml(issue.description)}</div>
            </div>
        </div>
    `).join('');

    container.querySelectorAll('.issue-item').forEach(item => {
        item.addEventListener('click', () => {
            const issue = (state.graphData.issues || []).find(i => i.id === item.dataset.issueId);
            focusIssue(issue);
        });
    });
}

export function setupIssueFilters() {
    document.getElementById('issue-severity-filter')?.addEventListener('change', populateIssueList);
}

function focusIssue(issue) {
    if (!issue) return;
    const focus = issue.focus || {};
    const edgeId = focus.edge_id;

    if (edgeId && state.cy) {
        let edge = state.cy.getElementById(edgeId);
        if (!edge.length && focus.node_ids?.length >= 2) {
            edge = state.cy.edges().filter(e =>
                e.data('source') === focus.node_ids[0] && e.data('target') === focus.node_ids[1]
            );
        }
        if (edge.length) {
            highlightDependencyPath(edge.first());
            showFocusedIssueDetails(issue, edge.first());
        }
    } else if (focus.node_ids?.length && state.cy) {
        clearHighlights();
        state.cy.elements().addClass('dimmed');
        const nodes = focus.node_ids
            .map(id => state.cy.getElementById(id))
            .filter(node => node.length);
        nodes.forEach(node => node.removeClass('dimmed').addClass('highlighted'));
        if (nodes.length > 0) {
            state.cy.fit(nodes.reduce((acc, node) => acc ? acc.union(node) : node, null), 80);
            showNodeDetails(nodes[0].data());
        }
    }

    if (edgeId) {
        focusLink3d(edgeId, focus.node_ids || []);
    } else if (focus.node_ids?.[0]) {
        focusNode3d(focus.node_ids[0]);
    }
}

// =====================================================
// Analysis Buttons
// =====================================================

export function setupAnalysisButtons() {
    document.getElementById('show-dependents')?.addEventListener('click', () => {
        if (state.selectedNode) showDependents(state.selectedNode);
    });

    document.getElementById('show-dependencies')?.addEventListener('click', () => {
        if (state.selectedNode) showDependencies(state.selectedNode);
    });

    document.getElementById('show-impact')?.addEventListener('click', () => {
        if (state.selectedNode) showFullImpact(state.selectedNode);
    });
}

export function enableAnalysisButtons(enabled) {
    ['show-dependents', 'show-dependencies', 'show-impact'].forEach(id => {
        const btn = document.getElementById(id);
        if (btn) btn.disabled = !enabled;
    });
}

function showDependents(node) {
    clearHighlights();
    state.cy.elements().addClass('dimmed');
    node.removeClass('dimmed').addClass('highlighted');
    node.incomers().removeClass('dimmed').addClass('highlighted');
}

function showDependencies(node) {
    clearHighlights();
    state.cy.elements().addClass('dimmed');
    node.removeClass('dimmed').addClass('highlighted');
    node.outgoers().removeClass('dimmed').addClass('highlighted');
}

function showFullImpact(node) {
    clearHighlights();
    state.cy.elements().addClass('dimmed');

    const visited = new Set();
    const queue = [node];

    while (queue.length > 0) {
        const current = queue.shift();
        if (visited.has(current.id())) continue;
        visited.add(current.id());

        current.removeClass('dimmed').addClass('highlighted');
        current.connectedEdges().removeClass('dimmed').addClass('highlighted');

        current.neighborhood('node').forEach(n => {
            if (!visited.has(n.id())) queue.push(n);
        });
    }

    state.cy.fit(state.cy.$('.highlighted'), 50);
}

// =====================================================
// Cluster View
// =====================================================

const CLUSTER_COLORS = [
    '#38bdf8',
    '#34d399',
    '#fbbf24',
    '#f472b6',
    '#a78bfa',
    '#fb7185',
    '#2dd4bf',
    '#c084fc'
];

let clusterControlsInitialized = false;

export function setupClusterView() {
    refreshClusterView();

    if (clusterControlsInitialized) return;
    clusterControlsInitialized = true;

    document.getElementById('detect-clusters')?.addEventListener('click', () => {
        refreshClusterView({ applyColors: true });
    });

    document.getElementById('clear-clusters')?.addEventListener('click', () => {
        clearClusterColors();
    });
}

export function refreshClusterView({ applyColors = false } = {}) {
    const container = document.getElementById('cluster-info');
    if (!container || !state.graphData) return;

    const clusters = detectClusters();
    if (applyColors) applyClusterColors(clusters);

    if (clusters.length === 0) {
        container.innerHTML = '<div class="no-data">No clusters detected</div>';
        return;
    }

    container.innerHTML = clusters.map((cluster, i) => `
        <div class="cluster-item" data-cluster="${i}">
            <span class="cluster-color" style="background: ${cluster.color}"></span>
            <div>
                <div class="cluster-header">Cluster ${i + 1} (${cluster.nodes.length} modules)</div>
                <div class="cluster-modules">${cluster.nodes.slice(0, 3).map(n => escapeHtml(n.label)).join(', ')}${cluster.nodes.length > 3 ? '...' : ''}</div>
            </div>
        </div>
    `).join('');

    container.querySelectorAll('.cluster-item').forEach(item => {
        item.addEventListener('click', () => {
            const clusterIdx = parseInt(item.dataset.cluster);
            highlightCluster(clusters[clusterIdx]);
        });
    });
}

function detectClusters() {
    if (!state.cy) return [];

    const clusters = [];
    const visited = new Set();

    state.cy.nodes().forEach(node => {
        if (visited.has(node.id())) return;

        const cluster = [];
        const queue = [node];

        while (queue.length > 0) {
            const current = queue.shift();
            if (visited.has(current.id())) continue;
            visited.add(current.id());
            cluster.push({
                id: current.id(),
                label: current.data('label')
            });

            current.neighborhood('node').forEach(n => {
                if (!visited.has(n.id())) queue.push(n);
            });
        }

        if (cluster.length > 1) {
            clusters.push({
                nodes: cluster,
                color: CLUSTER_COLORS[clusters.length % CLUSTER_COLORS.length]
            });
        }
    });

    return clusters
        .sort((a, b) => b.nodes.length - a.nodes.length)
        .map((cluster, index) => ({
            ...cluster,
            color: CLUSTER_COLORS[index % CLUSTER_COLORS.length]
        }));
}

function highlightCluster(cluster) {
    if (!cluster) return;
    clearHighlights();
    state.cy.elements().addClass('dimmed');

    const clusterNodeIds = new Set(cluster.nodes.map(n => n.id));
    const clusterNodes = state.cy.nodes().filter(n => clusterNodeIds.has(n.id()));
    clusterNodes.removeClass('dimmed').addClass('highlighted');
    clusterNodes.connectedEdges().filter(e =>
        clusterNodeIds.has(e.data('source')) &&
        clusterNodeIds.has(e.data('target'))
    ).removeClass('dimmed').addClass('highlighted');

    state.cy.fit(clusterNodes, 50);
}

function applyClusterColors(clusters) {
    if (!state.cy) return;

    state.cy.elements().removeData('clusterColor clusterIndex');

    clusters.forEach((cluster, index) => {
        const clusterNodeIds = new Set(cluster.nodes.map(n => n.id));
        cluster.nodes.forEach(node => {
            state.cy.getElementById(node.id).data({
                clusterColor: cluster.color,
                clusterIndex: index
            });
        });
        state.cy.edges().filter(edge =>
            clusterNodeIds.has(edge.data('source')) &&
            clusterNodeIds.has(edge.data('target'))
        ).data({
            clusterColor: cluster.color,
            clusterIndex: index
        });
    });
}

export function clearClusterColors() {
    if (!state.cy) return;

    state.cy.elements()
        .removeData('clusterColor clusterIndex')
        .removeClass('hidden highlighted dimmed dependency-source dependency-target search-match');
    state.cy.fit(undefined, 50);
}

// =====================================================
// Path Finder
// =====================================================

export function populatePathFinderSelects() {
    const sourceSelect = document.getElementById('path-from');
    const targetSelect = document.getElementById('path-to');
    if (!sourceSelect || !targetSelect || !state.graphData) return;

    // Filter to internal nodes only
    const internalNodes = state.graphData.nodes.filter(n => {
        const filePath = n.file_path;
        return filePath && !filePath.startsWith('[external]');
    });

    const options = internalNodes
        .sort((a, b) => a.label.localeCompare(b.label))
        .map(n => `<option value="${n.id}">${escapeHtml(n.label)}</option>`)
        .join('');

    sourceSelect.innerHTML = '<option value="">From module...</option>' + options;
    targetSelect.innerHTML = '<option value="">To module...</option>' + options;
}

export function setupJobButtons() {
    // Job buttons in the Jobs panel
    document.getElementById('job-entry-points')?.addEventListener('click', showEntryPoints);
    document.getElementById('job-path-finder')?.addEventListener('click', togglePathFinder);
    document.getElementById('job-simple-view')?.addEventListener('click', toggleSimpleView);
    document.getElementById('job-what-breaks')?.addEventListener('click', showWhatBreaks);

    // Find Path button in the Path Finder panel
    document.getElementById('find-path-btn')?.addEventListener('click', findPath);
}

function togglePathFinder() {
    const panel = document.getElementById('path-finder-panel');
    if (panel) {
        const isVisible = panel.style.display !== 'none';
        panel.style.display = isVisible ? 'none' : 'block';
    }
}

function findPath() {
    const sourceId = document.getElementById('path-from')?.value;
    const targetId = document.getElementById('path-to')?.value;
    const resultDiv = document.getElementById('path-result');

    if (!sourceId || !targetId || !state.cy || !resultDiv) {
        if (resultDiv && (!sourceId || !targetId)) {
            resultDiv.innerHTML = '<div class="no-path">Please select both source and target modules</div>';
        }
        return;
    }

    const source = state.cy.getElementById(sourceId);
    const target = state.cy.getElementById(targetId);

    const dijkstra = state.cy.elements().dijkstra(source, () => 1, false);
    const path = dijkstra.pathTo(target);

    clearHighlights();

    if (path.length === 0) {
        resultDiv.innerHTML = '<div class="no-path">No path found between these modules</div>';
        return;
    }

    state.cy.elements().addClass('dimmed');
    path.removeClass('dimmed').addClass('highlighted');
    state.cy.fit(path, 50);

    const nodes = path.filter('node').map(n => n.data('label'));
    resultDiv.innerHTML = `<div class="path-found">Path: ${nodes.join(' → ')}</div>`;
}

function showEntryPoints() {
    if (!state.cy) return;

    clearHighlights();
    state.cy.elements().addClass('dimmed');

    // Entry points are nodes that have outgoing edges but no incoming edges
    const entryPoints = state.cy.nodes().filter(n => {
        const inEdges = n.incomers('edge').filter(e => e.style('display') !== 'none');
        const outEdges = n.outgoers('edge').filter(e => e.style('display') !== 'none');
        return inEdges.length === 0 && outEdges.length > 0;
    });

    entryPoints.removeClass('dimmed').addClass('highlighted');

    const resultDiv = document.getElementById('job-result');
    if (resultDiv) {
        if (entryPoints.length === 0) {
            resultDiv.innerHTML = '<div class="job-result-message">No entry points found</div>';
        } else {
            resultDiv.innerHTML = `
                <div class="job-result-message">
                    <strong>Entry Points (${entryPoints.length}):</strong>
                    <ul>
                        ${entryPoints.map(n => `<li>${escapeHtml(n.data('label'))}</li>`).join('')}
                    </ul>
                </div>
            `;
        }
    }

    if (entryPoints.length > 0) {
        state.cy.fit(entryPoints, 50);
    }
}

function toggleSimpleView() {
    if (state.isSimpleView) {
        removeSimpleView();
    } else {
        applySimpleView();
    }
}

function applySimpleView() {
    if (!state.cy) return;

    let hiddenEdges = 0;
    let hiddenNodes = 0;

    state.cy.edges().forEach(edge => {
        const balance = edge.data('balance') ?? 0.5;
        if (balance >= 0.6) {
            edge.style('display', 'none');
            hiddenEdges++;
        }
    });

    state.cy.nodes().forEach(node => {
        const visibleEdges = node.connectedEdges().filter(e => e.style('display') !== 'none');
        if (visibleEdges.length === 0 && !node.data('file_path')?.includes('/src/')) {
            node.style('display', 'none');
            hiddenNodes++;
        }
    });

    state.isSimpleView = true;
    const btn = document.getElementById('job-simple-view');
    if (btn) btn.innerHTML = '📊 Show All';

    const resultDiv = document.getElementById('job-result');
    if (resultDiv) {
        resultDiv.innerHTML = `<div class="job-result-message">Simple View: Hidden ${hiddenEdges} edges, ${hiddenNodes} nodes (showing only problematic couplings)</div>`;
    }
}

function removeSimpleView() {
    if (!state.cy) return;

    state.cy.elements().style('display', 'element');
    state.isSimpleView = false;

    const btn = document.getElementById('job-simple-view');
    if (btn) btn.innerHTML = '📊 Simple View';

    const resultDiv = document.getElementById('job-result');
    if (resultDiv) {
        resultDiv.innerHTML = '';
    }
}

function showWhatBreaks() {
    if (!state.selectedNode || !state.cy) return;

    const dependents = state.selectedNode.incomers('node');
    const resultDiv = document.getElementById('job-result');

    if (!resultDiv) return;

    if (dependents.length === 0) {
        resultDiv.innerHTML = `<div class="what-breaks">No modules depend on ${state.selectedNode.data('label')}</div>`;
        return;
    }

    clearHighlights();
    state.cy.elements().addClass('dimmed');
    state.selectedNode.removeClass('dimmed').addClass('dependency-target');
    dependents.removeClass('dimmed').addClass('dependency-source');
    state.selectedNode.incomers('edge').removeClass('dimmed').addClass('highlighted');

    resultDiv.innerHTML = `
        <div class="what-breaks">
            <div class="what-breaks-header">Modules that would break if ${state.selectedNode.data('label')} changes:</div>
            <ul>
                ${dependents.map(n => `<li>${escapeHtml(n.data('label'))}</li>`).join('')}
            </ul>
        </div>
    `;

    state.cy.fit(state.selectedNode.union(dependents), 50);
}

export function updateWhatBreaksButton() {
    const btn = document.getElementById('job-what-breaks');
    if (btn) {
        btn.disabled = !state.selectedNode;
    }
}

// =====================================================
// Node Selection Handler
// =====================================================

let selectNodeCallback = null;

export function setSelectNodeCallback(callback) {
    selectNodeCallback = callback;
}

function selectNodeHandler(node) {
    if (selectNodeCallback) {
        selectNodeCallback(node);
    }
}

// =====================================================
// Utilities
// =====================================================

function getSeverityOrder(severity) {
    const order = { critical: 0, high: 1, medium: 2, low: 3 };
    return order[severity?.toLowerCase()] ?? 4;
}

function formatIssueType(type) {
    return type?.replace(/([A-Z])/g, ' $1').trim() || 'Issue';
}
