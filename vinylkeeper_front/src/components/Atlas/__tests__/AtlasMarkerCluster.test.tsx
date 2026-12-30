import { describe, it, expect, vi, beforeAll, afterAll, afterEach } from "vitest";
import { render, cleanup, fireEvent, waitFor } from "@testing-library/react";
import { MapContainer } from "react-leaflet";
import AtlasMarkerCluster, { AtlasCityMarker } from "@components/Atlas/AtlasMarkerCluster";

// jsdom lays nothing out: the map needs a size to know which markers are in view
const size = { clientWidth: 800, clientHeight: 600 };
const saved = Object.keys(size).map(
  (key) => [key, Object.getOwnPropertyDescriptor(HTMLElement.prototype, key)] as const
);

beforeAll(() => {
  // The clusters ask whether animations are reduced: jsdom has no matchMedia
  vi.stubGlobal("matchMedia", (query: string) => ({
    matches: false,
    media: query,
    addEventListener() {},
    removeEventListener() {},
  }));
  for (const [key, value] of Object.entries(size)) {
    Object.defineProperty(HTMLElement.prototype, key, { configurable: true, get: () => value });
  }
});

afterAll(() => {
  vi.unstubAllGlobals();
  for (const [key, descriptor] of saved) {
    if (descriptor) Object.defineProperty(HTMLElement.prototype, key, descriptor);
  }
});

afterEach(cleanup);

const city = (key: string, latitude: number, longitude: number, spotCount: number): AtlasCityMarker => ({
  key,
  latitude,
  longitude,
  country: "FR",
  city: key,
  spotCount,
});

// Paris and Versailles are 17 km apart: together from far, apart from close
const markers = [
  city("Paris", 48.8566, 2.3522, 5),
  city("Versailles", 48.8049, 2.1204, 2),
  city("Lyon", 45.764, 4.8357, 1),
];

const renderMap = (zoom: number, onSelectCity = vi.fn(), center: [number, number] = [47.3, 3.5]) =>
  render(
    <MapContainer center={center} zoom={zoom} maxZoom={19} style={{ width: 800, height: 600 }}>
      <AtlasMarkerCluster markers={markers} onSelectCity={onSelectCity} />
    </MapContainer>
  );

describe("AtlasMarkerCluster", () => {
  it("gathers close cities into a record that counts all their spots", async () => {
    const { container } = renderMap(5);

    await waitFor(() => expect(container.querySelector(".atlas-cluster__label")).not.toBeNull());
    const labels = [...container.querySelectorAll(".atlas-cluster__label")].map((label) => label.textContent);
    expect(labels).toContain("7");
  });

  it("shows each city on its own from close, and opens its spots when clicked", async () => {
    const onSelectCity = vi.fn();
    const { container } = renderMap(12, onSelectCity, [48.83, 2.24]);

    await waitFor(() => expect(container.querySelectorAll(".vinyl-marker").length).toBeGreaterThan(0));
    expect(container.querySelector(".atlas-cluster")).toBeNull();
    const paris = container.querySelector('.leaflet-marker-icon[title^="Paris"]');
    expect(paris).not.toBeNull();
    expect(paris?.querySelector(".vinyl-marker__count")?.textContent).toBe("5");

    fireEvent.click(paris as Element);
    expect(onSelectCity).toHaveBeenCalledWith("FR", "Paris");
  });
});
