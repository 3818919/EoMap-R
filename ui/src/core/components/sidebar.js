import { css, html, LitElement } from "lit";
import { customElement, property } from "lit/decorators.js";

import { unsafeHTML } from "lit/directives/unsafe-html.js";
import DrawIcon from "@vscode/codicons/src/icons/edit.svg";
import EraseIcon from "@vscode/codicons/src/icons/clear-all.svg";
import SamplerIcon from "@vscode/codicons/src/icons/symbol-color.svg";
import HandIcon from "@vscode/codicons/src/icons/move.svg";
import MagnifyIcon from "@vscode/codicons/src/icons/search.svg";
import ColorFillIcon from "@vscode/codicons/src/icons/paintcan.svg";
import StarIcon from "@vscode/codicons/src/icons/star-full.svg";
import UndoIcon from "@vscode/codicons/src/icons/discard.svg";
import RedoIcon from "@vscode/codicons/src/icons/redo.svg";

import "./action-group";
import "./sidebar-menubar";
import "./sidebar-button";

import { MenubarController } from "../controllers/menubar-controller";
import { KeybindingState } from "../state/keybinding-state";

const TOOLS = [
  { label: "Draw", key: "draw", icon: DrawIcon, kbd: "D" },
  { label: "Erase", key: "erase", icon: EraseIcon, kbd: "R" },
  { label: "Eyedropper", key: "eyedropper", icon: SamplerIcon, kbd: "I" },
  { label: "Move", key: "move", icon: HandIcon, kbd: "M" },
  { label: "Zoom", key: "zoom", icon: MagnifyIcon, kbd: "Z" },
  { label: "Fill", key: "fill", icon: ColorFillIcon, kbd: "F" },
  { label: "Entity", key: "entity", icon: StarIcon, kbd: "E" },
];

const KEYBINDING_MAP = TOOLS.reduce((map, tool) => {
  map.set(new KeybindingState(tool.kbd), tool.key);
  return map;
}, new Map());

@customElement("eomap-sidebar")
export class Sidebar extends LitElement {
  static get styles() {
    return css`
      :host {
        display: flex;
        justify-content: space-between;
        gap: 10px;
        padding: 12px clamp(8px, 1.9vw, 30px);
        box-sizing: border-box;
        pointer-events: none;
      }
      .actions {
        display: flex;
        align-items: center;
        gap: clamp(4px, .8vw, 12px);
        pointer-events: auto;
        min-width: 0;
      }
      @media (max-width: 580px) {
        :host {
          flex-wrap: wrap;
        }
      }
    `;
  }

  @property({ type: MenubarController })
  menubarController;

  @property({ type: String })
  selectedTool;

  @property({ type: Boolean })
  canUndo;

  @property({ type: Boolean })
  canRedo;

  renderMenubar() {
    if (this.menubarController) {
      return html`
        <eomap-sidebar-menubar .controller=${this.menubarController}>
        </eomap-sidebar-menubar>
      `;
    }
  }

  renderToolButtons() {
    return TOOLS.map(
      (tool) => html`
        <eomap-sidebar-button
          .value=${tool.key}
          .label=${`${tool.label} (${tool.kbd})`}
          .icon=${() => unsafeHTML(tool.icon)}
          ?selected=${tool.key === this.selectedTool}
          @click=${this.onToolClick}
        >
        </eomap-sidebar-button>
      `,
    );
  }

  render() {
    return html`
      <div class="actions" role="toolbar" aria-label="Map tools">
        ${this.renderMenubar()}
        ${this.renderToolButtons()}
      </div>
      <div class="actions" role="toolbar" aria-label="Edit history">
        <eomap-sidebar-button
          label="Undo"
          .icon=${() => unsafeHTML(UndoIcon)}
          ?disabled=${!this.canUndo}
          @click=${this.onUndoClick}
        >
        </eomap-sidebar-button>
        <eomap-sidebar-button
          label="Redo"
          .icon=${() => unsafeHTML(RedoIcon)}
          ?disabled=${!this.canRedo}
          @click=${this.onRedoClick}
        >
        </eomap-sidebar-button>
      </eomap-action-group>
    `;
  }

  onToolClick(event) {
    const value = event.target.value;
    if (value) {
      event.preventDefault();
      this.dispatchEvent(new CustomEvent("tool-selected", { detail: value }));
    }
  }

  onUndoClick(event) {
    event.preventDefault();
    this.dispatchEvent(new CustomEvent("undo"));
  }

  onRedoClick(event) {
    event.preventDefault();
    this.dispatchEvent(new CustomEvent("redo"));
  }

  getToolKeyForKeybinding(event) {
    for (let keybinding of KEYBINDING_MAP.keys()) {
      if (keybinding.triggeredBy(event)) {
        return KEYBINDING_MAP.get(keybinding);
      }
    }
    return null;
  }
}
