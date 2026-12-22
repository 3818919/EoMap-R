import { css, html, LitElement } from "lit";
import { customElement, property } from "lit/decorators.js";

import "@spectrum-web-components/action-button/sp-action-button";
import "@spectrum-web-components/icon/sp-icon";
import "@spectrum-web-components/overlay/overlay-trigger";
import "@spectrum-web-components/tooltip/sp-tooltip";

@customElement("eomap-sidebar-button")
export class SidebarButton extends LitElement {
  static get styles() {
    return css`
      sp-action-button {
        display: inline-flex;
        width: 38px;
        height: 38px;
        background: #323334;
        color: #d1d2d2;
        border-radius: 5px;
        --spectrum-alias-component-border-radius: 5px;
      }
      sp-action-button:hover, sp-action-button[selected] {
        background: #515253;
        color: #fff;
      }
      sp-action-button[disabled] {
        color: #767778;
      }
      sp-icon {
        color: inherit;
      }
      sp-icon svg {
        width: 20px;
        height: 20px;
        display: block;
      }
      sp-icon svg path {
        fill: currentColor;
      }
    `;
  }

  @property()
  label = "";

  @property({ attribute: false })
  icon = undefined;

  @property({ type: Boolean })
  selected = false;

  @property({ type: Boolean })
  disabled = false;

  @property()
  value = "";

  render() {
    return html`
      <overlay-trigger placement="bottom">
        <sp-action-button
          quiet
          label=${this.label}
          slot="trigger"
          ?selected=${this.selected}
          ?disabled=${this.disabled}
          value=${this.value}
        >
          <sp-icon slot="icon">${this.icon()}</sp-icon>
        </sp-action-button>
        <sp-tooltip
          style="--spectrum-tooltip-background-color: var(--spectrum-global-color-gray-200); --spectrum-tooltip-neutral-background-color: var(--spectrum-global-color-gray-200);"
          slot="hover-content"
          open
        >
          ${this.label}
        </sp-tooltip>
      </overlay-trigger>
    `;
  }
}
