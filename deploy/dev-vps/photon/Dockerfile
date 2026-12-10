# Photon (D-0318): place search over OpenStreetMap, on the stack's private network only. The jar
# is komoot's release, checked against the SHA-256 GitHub publishes for it; the index (Europe,
# GraphHopper's Photon 1.x database) is mounted from /opt/songbird/photon.
FROM eclipse-temurin:21-jre-noble@sha256:d8c4be3c3bfbb003cf84ce7ad32dd73533cee8f21bd8a0a1f9a38eaddcdfd443
ADD --checksum=sha256:a89707c0045e4807b2a1180e132e68e108d998709f48b6c94b98a6e281f571a5 \
    https://github.com/komoot/photon/releases/download/1.3.0/photon-1.3.0.jar /opt/photon/photon.jar
RUN chmod 0444 /opt/photon/photon.jar
USER 65532:65532
WORKDIR /photon
EXPOSE 2322
ENTRYPOINT ["java", "-XX:+UseG1GC", "-Xms1g", "-Xmx4g", "-jar", "/opt/photon/photon.jar"]
