import { describe, it, expect } from "vitest";
import { clusterIcon, clusterSize, spotIcon } from "@components/Atlas/atlasClusterIcons";

const html = (icon: ReturnType<typeof clusterIcon>) => String(icon.options.html);

describe("Atlas cluster icons", () => {
  it("grows the record with the number of spots", () => {
    expect(clusterSize(2)).toBe("small");
    expect(clusterSize(9)).toBe("small");
    expect(clusterSize(10)).toBe("medium");
    expect(clusterSize(99)).toBe("medium");
    expect(clusterSize(100)).toBe("large");
  });

  it("writes the number of spots on the label of the record, centered on its place", () => {
    const icon = clusterIcon(42);

    expect(html(icon)).toContain('class="atlas-cluster atlas-cluster--medium"');
    expect(html(icon)).toContain('<span class="atlas-cluster__label">42</span>');
    expect(icon.options.iconSize).toEqual([48, 48]);
    expect(icon.options.iconAnchor).toEqual([24, 24]);
  });

  it("shows the number of spots of a city only when it has several", () => {
    expect(String(spotIcon(1, "vinyl spot").options.html)).not.toContain("vinyl-marker__count");
    expect(String(spotIcon(3, "vinyl spot").options.html)).toContain('<span class="vinyl-marker__count">3</span>');
    expect(String(spotIcon(3, "vinyl spot").options.html)).toContain('alt="vinyl spot"');
  });
});
