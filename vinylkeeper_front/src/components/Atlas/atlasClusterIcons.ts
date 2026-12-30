import { DivIcon } from "leaflet";

export type ClusterSize = "small" | "medium" | "large";

/** Diameter of a cluster in pixels: the record grows with the number of spots it holds */
const CLUSTER_DIAMETER: Record<ClusterSize, number> = { small: 40, medium: 48, large: 58 };

const SPOT_SIZE = 28;

export function clusterSize(spotCount: number): ClusterSize {
  if (spotCount < 10) return "small";
  if (spotCount < 100) return "medium";
  return "large";
}

/** Several cities seen from far: a record with the number of their spots on its label */
export function clusterIcon(spotCount: number): DivIcon {
  const size = clusterSize(spotCount);
  const diameter = CLUSTER_DIAMETER[size];
  return new DivIcon({
    html: `<div class="atlas-cluster atlas-cluster--${size}"><span class="atlas-cluster__label">${spotCount}</span></div>`,
    className: "",
    iconSize: [diameter, diameter],
    iconAnchor: [diameter / 2, diameter / 2],
  });
}

/** One city: the record of the Atlas, with its number of spots when there are several */
export function spotIcon(spotCount: number, alt: string): DivIcon {
  const badge = spotCount > 1 ? `<span class="vinyl-marker__count">${spotCount}</span>` : "";
  return new DivIcon({
    html: `<div class="vinyl-marker"><img src="/images/vinylKeeper.svg" alt="${alt}" />${badge}</div>`,
    className: "",
    iconSize: [SPOT_SIZE, SPOT_SIZE],
    iconAnchor: [SPOT_SIZE / 2, SPOT_SIZE / 2],
    popupAnchor: [0, -SPOT_SIZE / 2],
  });
}
