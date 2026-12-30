import { useEffect, useRef } from "react";
import { useMap } from "react-leaflet";
import { Marker, type Layer } from "leaflet";
import { MarkerClusterGroup } from "leaflet.markercluster";
import { useTranslation } from "react-i18next";
import { clusterIcon, spotIcon } from "@components/Atlas/atlasClusterIcons";
import { localizedCountry } from "@utils/i18n";

export interface AtlasCityMarker {
  key: string;
  latitude: number;
  longitude: number;
  country: string;
  city: string;
  /** Number of spots of the city */
  spotCount: number;
}

interface AtlasMarkerClusterProps {
  markers: AtlasCityMarker[];
  onSelectCity: (country: string, city: string) => void;
}

/**
 * The cities of the Atlas, gathered into clusters when they are close at the current zoom. A cluster shows the
 * number of spots of its cities and zooms on them when clicked. Markers far from the view are left out of the map.
 */
export default function AtlasMarkerCluster({ markers, onSelectCity }: AtlasMarkerClusterProps) {
  const map = useMap();
  const { t } = useTranslation("atlas");
  const groupRef = useRef<MarkerClusterGroup | null>(null);
  // The number of spots of each marker, read back when its cluster draws its icon
  const spotCounts = useRef(new WeakMap<Marker, number>());
  const onSelectRef = useRef(onSelectCity);

  useEffect(() => {
    onSelectRef.current = onSelectCity;
  }, [onSelectCity]);

  useEffect(() => {
    const countSpots = (children: Marker[]) =>
      children.reduce((total, marker) => total + (spotCounts.current.get(marker) ?? 1), 0);
    const group = new MarkerClusterGroup({
      showCoverageOnHover: false,
      maxClusterRadius: 60,
      chunkedLoading: true,
      iconCreateFunction: (cluster) => clusterIcon(countSpots(cluster.getAllChildMarkers())),
      clusterLabel: (cluster) => t("byCountry.spots", { count: countSpots(cluster.getAllChildMarkers()) }),
    });
    // The plugin is typed for Leaflet 2: on Leaflet 1.9 its group is a layer all the same
    const layer = group as unknown as Layer;
    map.addLayer(layer);
    groupRef.current = group;
    return () => {
      map.removeLayer(layer);
      groupRef.current = null;
    };
  }, [map, t]);

  useEffect(() => {
    const group = groupRef.current;
    if (!group) return;
    group.clearLayers();
    const layers = markers.map((city) => {
      const place = [city.city, city.country && localizedCountry(city.country)].filter(Boolean).join(", ");
      const marker = new Marker([city.latitude, city.longitude], {
        icon: spotIcon(city.spotCount, t("map.markerAlt")),
        title: `${place} (${t("byCountry.spots", { count: city.spotCount })})`,
      });
      spotCounts.current.set(marker, city.spotCount);
      marker.on("click", () => onSelectRef.current(city.country, city.city));
      return marker;
    });
    group.addLayers(layers);
  }, [markers, t]);

  return null;
}
