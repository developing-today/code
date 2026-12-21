import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.ObjectMapper;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;
import org.neo4j.dbms.api.DatabaseManagementServiceBuilder;
import org.neo4j.graphdb.GraphDatabaseService;
import static org.neo4j.configuration.GraphDatabaseSettings.DEFAULT_DATABASE_NAME;

// Verification only. Execute the trusted, generated fixture on a fresh embedded database.
public final class CheckGraph {
    static void check(GraphDatabaseService db, String query, Map<String,Object> args, long expected) {
        try (var tx = db.beginTx()) {
            try (var result = tx.execute(query, args)) {
                long actual = ((Number) result.next().get("applied")).longValue();
                if (actual != expected || result.hasNext()) {
                    throw new AssertionError("Expected " + expected + ", got " + actual + " for " + query);
                }
            }
            tx.commit();
        }
    }

    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Usage: CheckGraph BUNDLE");
        Path root = Path.of(args[0]);
        List<Map<String,Object>> rows = new ObjectMapper().readValue(
            root.resolve("objects.json").toFile(), new TypeReference<>() {});
        Map<String,Object> params = Map.of("rows", rows);
        var service = new DatabaseManagementServiceBuilder(Files.createTempDirectory("neo4j-id")).build();
        try {
            var db = service.database(DEFAULT_DATABASE_NAME);
            db.executeTransactionally(Files.readString(root.resolve("schema.cypher")));
            for (int pass = 1; pass <= 2; pass++) {
                for (String file : List.of("vertices", "directed", "shared", "properties")) {
                    int count = switch (file) { case "vertices" -> 9; case "shared" -> 1; default -> 3; };
                    check(db, Files.readString(root.resolve(file + ".cypher")), params, count);
                }
                check(db, "MATCH (n:IdObject) RETURN count(n) AS applied", Map.of(), 9);
                check(db, "MATCH (n:IdObject) RETURN count(DISTINCT n.id) AS applied", Map.of(), 9);
                check(db, "MATCH ()-[e]->() RETURN count(e) AS applied", Map.of(), 7);
                check(db, """
                    MATCH (a:IdObject {label:'A'})-[e:ID_LINK {relation:'cites'}]->(b:IdObject {label:'B'})
                    RETURN count(DISTINCT e.id) AS applied
                    """, Map.of(), 2);
                check(db, """
                    MATCH (a:IdObject {label:'A'})-[c:ID_LINK {relation:'cites'}]->(b:IdObject {label:'B'}),
                          (b)-[p:ID_PEER]-(a),
                          (link:IdObject)-[s:ID_LINK {relation:'supports'}]->(shared:IdObject),
                          (link)-[:ID_PROPERTY]->(num:IdObject {key:'score',value:95})
                                -[:ID_PROPERTY]->(review:IdObject {key:'reviewed',value:true}),
                          (link)-[:ID_PROPERTY]->(txt:IdObject {key:'score',value:'95'})
                    WHERE link.id=c.id AND shared.id=p.id AND review.subject=num.id
                      AND num.subject=c.id AND txt.subject=c.id AND num.id<>txt.id
                    RETURN count(*) AS applied
                    """, Map.of(), 1);
                System.out.println("Neo4j pass " + pass + ": 9 IDs, 7 relationships, typed multi-hop evidence verified");
            }
        } finally {
            service.shutdown();
        }
    }
}
